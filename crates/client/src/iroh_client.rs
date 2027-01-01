use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use http_body_util::BodyExt;
use hyper_util::rt::TokioIo;
use identity::{Id, PrivateKey, PublicKey};
use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointId, SecretKey, TransportAddr};
use tokio::runtime::{Builder, Handle};
use tokio::sync::{OnceCell, watch};
use tokio_util::task::AbortOnDropHandle;
use tracing::{debug, info, warn};

use crate::color::green;

/// HTTP/1.1, every request has its own stream.
const PROTOCOL: &[u8] = b"http-remote-pc-control/1";
/// Finding a PC the first time takes a few seconds.
pub(crate) const CONNECT: Duration = Duration::from_secs(20);
const LONGEST_RETRY: Duration = Duration::from_secs(30);

type Connected = watch::Receiver<Option<Connection>>;

/// Keeps a connection to every PC that was used, because a new one takes too long for a key press.
/// Has its own threads, so that encrypting uploads doesn't slow down the shortcuts. Nothing starts without a PC.
#[derive(Clone)]
pub(crate) struct IrohClient(Arc<Inner>);

struct Inner {
    key: PrivateKey,
    runtime: Mutex<Option<Handle>>,
    endpoint: OnceCell<Endpoint>,
    pcs: Mutex<HashMap<PublicKey, Connected>>,
}

impl IrohClient {
    pub(crate) fn new(key: PrivateKey) -> Self {
        let inner = Inner { key, runtime: Mutex::default(), endpoint: OnceCell::new(), pcs: Mutex::default() };
        Self(Arc::new(inner))
    }

    /// Waits until the PC is reachable.
    pub(crate) async fn connect(&self, id: &Id, key: &PublicKey) -> Result<()> {
        let mut connected = self.connection(id, key)?;
        let wait = tokio::time::timeout(CONNECT, connected.wait_for(Option::is_some)).await;
        wait.ok()
            .with_context(|| format!("Unable to find {id} over iroh, is http-remote-pc-control running there?"))??;
        Ok(())
    }

    /// Dropping the future stops the request.
    pub(crate) async fn send(&self, id: &Id, key: &PublicKey, request: reqwest::Request) -> Result<(u16, String)> {
        let mut connected = self.connection(id, key)?;
        let work = async move {
            let connection = connected.wait_for(Option::is_some).await?.clone().context("not connected")?;
            exchange(&connection, request).await
        };
        AbortOnDropHandle::new(self.handle()?.spawn(work)).await?
    }

    /// One connection to any key, for pairing.
    pub(crate) async fn connect_once(&self, key: &PublicKey) -> Result<Once> {
        let (client, server, handle) = (self.clone(), endpoint_id(key)?, self.handle()?);
        let connect = async move {
            let endpoint = client.endpoint().await?;
            Ok::<_, anyhow::Error>(endpoint.connect(server, PROTOCOL).await?)
        };
        let connect = AbortOnDropHandle::new(handle.spawn(connect));
        let connection = tokio::time::timeout(CONNECT, connect).await.context("Nobody answered")???;
        Ok(Once { connection, handle })
    }

    fn connection(&self, id: &Id, key: &PublicKey) -> Result<Connected> {
        let server = endpoint_id(key)?;
        let handle = self.handle()?;
        let mut pcs = self.0.pcs.lock().unwrap_or_else(PoisonError::into_inner);
        let connected = pcs.entry(key.clone()).or_insert_with(|| {
            let (sender, receiver) = watch::channel(None);
            handle.spawn(self.clone().keep_connected(id.clone(), server, sender));
            receiver
        });
        Ok(connected.clone())
    }

    async fn keep_connected(self, id: Id, server: EndpointId, sender: watch::Sender<Option<Connection>>) {
        let mut pause = Duration::from_millis(500);
        loop {
            let connection = async { Ok::<_, anyhow::Error>(self.endpoint().await?.connect(server, PROTOCOL).await?) };
            match connection.await {
                Ok(connection) => {
                    pause = Duration::from_millis(500);
                    sender.send_replace(Some(connection.clone()));
                    log_ways(&id, &connection).await;
                    sender.send_replace(None);
                    info!("Lost the connection to {} (iroh), trying again", green(&id));
                }
                Err(e) => debug!("Unable to connect to {id} over iroh: {e:#}"),
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(LONGEST_RETRY);
        }
    }

    async fn endpoint(&self) -> Result<&Endpoint> {
        let create = || async {
            let key = SecretKey::from_bytes(self.0.key.seed());
            let endpoint = Endpoint::builder(presets::N0).secret_key(key).bind().await?;
            let online = endpoint.clone();
            tokio::spawn(async move {
                if tokio::time::timeout(CONNECT, online.online()).await.is_err() {
                    warn!("iroh's servers don't answer. PCs can only be reached by address");
                }
            });
            Ok(endpoint)
        };
        self.0.endpoint.get_or_try_init(create).await
    }

    fn handle(&self) -> Result<Handle> {
        let mut runtime = self.0.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(handle) = &*runtime {
            return Ok(handle.clone());
        }
        let new = Builder::new_multi_thread().worker_threads(2).thread_name("iroh").enable_all().build()?;
        let handle = new.handle().clone();
        // it runs until the process ends
        std::mem::forget(new);
        *runtime = Some(handle.clone());
        Ok(handle)
    }
}

pub(crate) struct Once {
    connection: Connection,
    handle: Handle,
}

impl Once {
    pub(crate) async fn send(&self, request: reqwest::Request) -> Result<(u16, String)> {
        let connection = self.connection.clone();
        AbortOnDropHandle::new(self.handle.spawn(async move { exchange(&connection, request).await })).await?
    }
}

fn endpoint_id(key: &PublicKey) -> Result<EndpointId> {
    let key = key.ed25519().context("iroh needs an Ed25519 key")?;
    Ok(EndpointId::from_bytes(&key)?)
}

async fn exchange(connection: &Connection, request: reqwest::Request) -> Result<(u16, String)> {
    let mut request: http::Request<reqwest::Body> = request.try_into()?;
    let host = request.uri().host().unwrap_or_default().parse()?;
    request.headers_mut().insert(http::header::HOST, host);
    let path = request.uri().path_and_query().map_or("/", |path| path.as_str()).parse()?;
    *request.uri_mut() = path;
    let (send, receive) = connection.open_bi().await?;
    let stream = TokioIo::new(tokio::io::join(receive, send));
    let (mut sender, http) = hyper::client::conn::http1::handshake(stream).await?;
    let _http = AbortOnDropHandle::new(tokio::spawn(http));
    let response = sender.send_request(request).await?;
    let status = response.status().as_u16();
    let body = response.into_body().collect().await?.to_bytes();
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// One line when a PC is connected, and when it's reached in another way. Returns when the connection is lost.
async fn log_ways(id: &Id, connection: &Connection) {
    let mut last = None;
    while connection.close_reason().is_none() {
        let selected = connection
            .paths()
            .iter()
            .find(|path| path.is_selected())
            .map(|path| (path.remote_addr().clone(), path.rtt().as_millis()));
        if let Some((address, ms)) = selected
            && last.as_ref() != Some(&address)
        {
            let ms = ms.max(1);
            match &address {
                TransportAddr::Ip(ip) => {
                    info!("Connected to {} directly at {} (iroh, {ms} ms)", green(id), ip.ip().to_canonical());
                }
                _ => info!("Connected to {} through the relay (iroh, {ms} ms)", green(id)),
            }
            last = Some(address);
        }
        tokio::select! {
            _ = connection.closed() => {}
            () = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
    }
}

/// Checks the answer of a pairing request.
pub(crate) fn expect_success((status, body): (u16, String)) -> Result<String> {
    if status >= 400 {
        let message = serde_json::from_str::<serde_json::Value>(&body).ok();
        let message = message.as_ref().and_then(|json| json["message"].as_str()).unwrap_or(&body);
        bail!("{message}");
    }
    ensure!(status >= 200, "Unexpected answer {status}");
    Ok(body)
}
