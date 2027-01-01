use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use identity::{Id, PublicKey};
use reqwest::Method;
use serde::Serialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use tracing::{debug, info};

use crate::agent::{HttpAgent, Target};
use crate::color::{gray, green, yellow};
use crate::context::request_id;
use crate::multipart::{self, Deadline};
use crate::services::file::FileUpload;

#[derive(Clone, Debug)]
pub struct HttpSettings {
    /// PC name to its ID or its address, with or without a port. Commands can also use an ID or an address directly.
    pub ips: BTreeMap<String, String>,
    pub client_port: u16,
    /// Timeout of a request that doesn't have its own one.
    pub timeout: Duration,
}

/// The only place that knows the HTTP library. Services pass a PC name, a path and a payload.
pub struct HttpClient {
    agent: HttpAgent,
    settings: HttpSettings,
}

#[derive(Default)]
pub struct RequestOptions<'a, P: Serialize = ()> {
    pub query: &'a [(&'a str, &'a str)],
    pub payload: Option<&'a P>,
    /// Sent instead of a payload.
    pub files: &'a [FileUpload],
    pub timeout: Option<Duration>,
}

struct Failure {
    status: Option<u16>,
    message: String,
    response: Option<String>,
}

impl HttpClient {
    pub fn new(agent: HttpAgent, settings: HttpSettings) -> Self {
        Self { agent, settings }
    }

    pub async fn get<T: DeserializeOwned>(&self, client: &str, url: &str) -> Result<T> {
        self.request(Method::GET, client, url, RequestOptions::<()>::default()).await
    }

    pub async fn post<P: Serialize>(&self, client: &str, url: &str, payload: &P) -> Result<()> {
        self.request::<_, IgnoredAny>(
            Method::POST,
            client,
            url,
            RequestOptions { payload: Some(payload), ..Self::options() },
        )
        .await
        .map(|_| ())
    }

    pub async fn patch<P: Serialize>(&self, client: &str, url: &str, payload: &P) -> Result<()> {
        self.request::<_, IgnoredAny>(
            Method::PATCH,
            client,
            url,
            RequestOptions { payload: Some(payload), ..Self::options() },
        )
        .await
        .map(|_| ())
    }

    pub async fn delete(&self, client: &str, url: &str, query: &[(&str, &str)]) -> Result<()> {
        self.request::<_, IgnoredAny>(Method::DELETE, client, url, RequestOptions::<()> { query, ..Self::options() })
            .await
            .map(|_| ())
    }

    fn options<'a, P: Serialize>() -> RequestOptions<'a, P> {
        RequestOptions { query: &[], payload: None, files: &[], timeout: None }
    }

    /// For requests with a payload and an answer, a query or their own timeout.
    pub async fn request<P: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        client: &str,
        url: &str,
        options: RequestOptions<'_, P>,
    ) -> Result<T> {
        let target = self.target(client, url)?;
        let server = target.url();
        let payload = options.payload.map(serde_json::to_string).transpose()?;
        let full_url = reqwest::Url::parse_with_params(&format!("{server}{url}"), options.query)?;
        let shown = match options.files {
            [] => payload.clone().unwrap_or_default(),
            [file] => format!("{} ({} bytes)", file.path, file.content.size()),
            files => format!("{} files ({} bytes)", files.len(), files.iter().map(|f| f.content.size()).sum::<u64>()),
        };
        let path = &full_url.as_str()[server.len().min(full_url.as_str().len())..];
        let path = path.trim_end_matches('?');
        debug!("Executing {method} {server}{path} {shown}");
        match self.send(method.clone(), &target, path, payload, options.files, options.timeout).await {
            Ok((status, body)) => {
                let result = match body.as_str() {
                    "" => "void",
                    _ if !options.files.is_empty() => "saved",
                    body => body,
                };
                info!("{method}:{status} {} {} {shown} {} {result}", green(client), yellow(path), gray("==>>"));
                let json = if status == 204 || body.is_empty() { "null" } else { &body };
                serde_json::from_str(json)
                    .map_err(|e| anyhow!("{method}:{client}:{status} {server}{path} Failed to parse {body}: {e}"))
            }
            Err(failure) => {
                let status = failure.status.map_or("FAIL".to_owned(), |s| s.to_string());
                bail!(
                    "{method}:{client}:{status} {server}{path} {} {shown} ==>> {}",
                    failure.message,
                    failure.response.as_deref().unwrap_or("void"),
                )
            }
        }
    }

    /// Connections over HTTPS are made for every request, but iroh has to find the PC first.
    pub async fn connect(&self, client: &str) -> Result<()> {
        match self.target(client, "connect")? {
            Target::Address(_) => Ok(()),
            Target::Id(id) => self.agent.iroh.connect(&id, &self.key(&id)?).await,
        }
    }

    fn key(&self, id: &Id) -> Result<PublicKey> {
        let key = self.agent.pcs.get(&id.to_string())?;
        key.with_context(|| format!("{id} isn't paired, run: hotkey-hub --pair {id}"))
    }

    fn target(&self, client: &str, url: &str) -> Result<Target> {
        let ips = &self.settings.ips;
        // a misspelled name shouldn't become an address
        let is_address = ips.is_empty()
            || Target::parse_id(client).is_some()
            || client.contains(['.', ':'])
            || client == "localhost";
        let host = match ips.get(client) {
            Some(host) => host,
            None if is_address && !client.is_empty() => client,
            None => {
                let known: Vec<_> = ips.keys().map(String::as_str).collect();
                bail!("Can't execute {url}, unknown PC \"{client}\". Available are: {}", known.join(", "));
            }
        };
        if let Some(id) = Target::parse_id(host) {
            return Ok(Target::Id(id));
        }
        match host.split_once(':') {
            Some((_, port)) if port.parse::<u16>().is_err() => {
                bail!("Invalid port in ips.{client}=\"{host}\"")
            }
            Some(_) => Ok(Target::Address(host.to_owned())),
            None => Ok(Target::Address(format!("{host}:{}", self.settings.client_port))),
        }
    }

    async fn send(
        &self,
        method: Method,
        target: &Target,
        path: &str,
        payload: Option<String>,
        files: &[FileUpload],
        timeout: Option<Duration>,
    ) -> Result<(u16, String), Failure> {
        let timeout = timeout.unwrap_or(self.settings.timeout);
        let server = match target {
            Target::Address(address) => format!("https://{address}"),
            // iroh encrypts everything itself
            Target::Id(id) => format!("http://{id}"),
        };
        let mut request = self.agent.https.request(method, format!("{server}{path}"));
        if let Some(id) = request_id() {
            request = request.header("x-request-id", id.as_ref());
        }
        if let Some(payload) = payload {
            request = request.header("Content-Type", "application/json").body(payload);
        }
        let failure = |message| Failure { status: None, message, response: None };
        let deadline = Deadline::new(timeout);
        if !files.is_empty() {
            let form = multipart::form(files, &deadline).map_err(|e| failure(format!("{e:#}")))?;
            request = request.multipart(form);
        }
        if let Target::Id(id) = target {
            let key = self.key(id).map_err(|e| failure(format!("{e:#}")))?;
            let request = request.build().map_err(|e| failure(e.to_string()))?;
            let result = deadline.wait(self.agent.iroh.send(id, &key, request)).await;
            let result = result.ok_or_else(|| failure(timed_out(timeout)))?;
            return check_status(result.map_err(|e| failure(format!("{e:#}")))?);
        }
        let exchange = async move {
            let response = request.send().await?;
            Ok::<_, reqwest::Error>((response.status().as_u16(), response.text().await?))
        };
        let result = if files.is_empty() {
            deadline.wait(exchange).await
        } else {
            let upload = async move { deadline.wait(exchange).await };
            on_other_thread(upload).await.map_err(|e| failure(format!("{e:#}")))?
        };
        match result {
            None => Err(failure(timed_out(timeout))),
            Some(Err(error)) => Err(failure(root_cause(&error))),
            Some(Ok(result)) => check_status(result),
        }
    }
}

fn timed_out(timeout: Duration) -> String {
    format!("Request timed out after {}ms", timeout.as_millis())
}

fn check_status((status, body): (u16, String)) -> Result<(u16, String), Failure> {
    if status >= 400 {
        return Err(Failure { status: Some(status), message: String::new(), response: Some(body) });
    }
    Ok((status, body))
}

/// Encrypting big files takes long, and key presses would wait for it. Stops if the returned future is dropped.
async fn on_other_thread<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T> {
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let run = move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(async {
            tokio::select! {
                result = work => Ok(result),
                _ = stopped => bail!("the upload was stopped"),
            }
        })
    };
    let result = tokio::task::spawn_blocking(run).await?;
    drop(stop);
    result
}

/// `reqwest` only says "error sending request", the reason is at the end of the chain.
fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    let text = cause.to_string();
    if text.contains("UnknownIssuer") {
        return "This PC isn't paired, run: hotkey-hub --pair <its ID or address>".to_owned();
    }
    text
}
