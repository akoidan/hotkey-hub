//! Pretends to be http-remote-pc-control on localhost: checks certificates, answers and remembers what it was asked.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum_server::tls_rustls::RustlsConfig;
use identity::{KeyFolder, PrivateKey};
use rcgen::CertificateParams;
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig};
use rustls_pki_types::PrivateKeyDer;
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub pc: String,
    pub method: String,
    /// With the query.
    pub url: String,
    pub body: Value,
    pub request_id: String,
}

/// What was asked, shared by all fake PCs of a test.
pub type Requests = Arc<Mutex<Vec<Request>>>;

#[derive(Clone)]
struct Pc {
    name: String,
    version: String,
    requests: Requests,
}

/// All fake PCs have the same key. Pairs them with the hotkey-hub that has this config folder.
pub fn pair(dir: &Path) -> Result<()> {
    KeyFolder::new(dir.join("pcs")).save("K7QM-2XRD", &key().public_key()?)
}

fn key() -> PrivateKey {
    PrivateKey::from_seed([7; 32])
}

/// Returns the port.
pub async fn start(name: &str, version: &str, dir: &Path, requests: Requests) -> Result<u16> {
    let pc = Pc { name: name.to_owned(), version: version.to_owned(), requests };
    let router = Router::new().fallback(answer).with_state(pc);
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let tls = RustlsConfig::from_config(Arc::new(tls(dir)?));
    let server = axum_server::from_tcp_rustls(listener, tls)?;
    tokio::spawn(server.serve(router.into_make_service()));
    Ok(port)
}

/// Only lets in the hotkey-hub with the private key of this folder.
#[allow(deprecated)] // the ring provider
fn tls(dir: &Path) -> Result<ServerConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let certificate = |key: &PrivateKey| -> Result<_> {
        let key = key.key_pair()?;
        let certificate = CertificateParams::new(vec!["hotkey-hub".to_owned()])?.self_signed(&key)?;
        Ok((certificate.der().clone(), PrivateKeyDer::Pkcs8(key.serialize_der().into())))
    };
    let mut roots = RootCertStore::empty();
    roots.add(certificate(&PrivateKey::load_or_create(&dir.join("private.key"))?)?.0)?;
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build()?;
    let (certificate, key) = certificate(&key())?;
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![certificate], key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// Files become a list, and their data is text.
async fn read(request: axum::extract::Request) -> Option<Value> {
    if request.headers().get("content-type").is_none_or(|kind| !kind.as_bytes().starts_with(b"multipart/")) {
        return serde_json::from_slice(&Bytes::from_request(request, &()).await.ok()?).ok();
    }
    let mut parts = Multipart::from_request(request, &()).await.ok()?;
    let mut files = Vec::new();
    while let Some(part) = parts.next_field().await.ok()? {
        let header = |name| part.headers().get(name).map(|h| String::from_utf8_lossy(h.as_bytes()).into_owned());
        let mut file = json!({"path": part.file_name(), "mode": header("x-file-mode"), "user": header("x-file-user")});
        let data = part.bytes().await.ok()?;
        file["data"] = data.escape_ascii().to_string().into();
        file["size"] = data.len().into();
        files.push(file);
    }
    Some(files.into())
}

async fn answer(State(pc): State<Pc>, request: axum::extract::Request) -> Response {
    let (method, uri, headers) = (request.method().clone(), request.uri().clone(), request.headers().clone());
    let body = read(request).await.unwrap_or_default();
    let request = Request {
        pc: pc.name.clone(),
        method: method.to_string(),
        url: uri.to_string(),
        body: body.clone(),
        request_id: headers.get("x-request-id").and_then(|h| h.to_str().ok()).unwrap_or_default().to_owned(),
    };
    pc.requests.lock().unwrap_or_else(PoisonError::into_inner).push(request);
    // two keys with a special meaning
    match body["keys"][0].as_str() {
        Some("f13") => return (StatusCode::INTERNAL_SERVER_ERROR, "broken key").into_response(),
        Some("f14") => tokio::time::sleep(Duration::from_millis(300)).await,
        _ => {}
    }
    let path: Vec<&str> = uri.path().split('/').skip(1).collect();
    let bounds = json!({"x": 1, "y": 2, "width": 300, "height": 400});
    let window = |wid: i64| json!({"wid": wid, "title": "L2", "bounds": bounds, "parentWid": 0, "opacity": 1});
    let id = |text: &str| text.parse::<i64>().unwrap_or_default();
    let json = match (method.as_str(), path.as_slice()) {
        ("GET", ["app", "ping"]) => json!({"version": pc.version}),
        ("GET", ["process"]) if uri.query() == Some("name=nothing") => json!([]),
        ("GET", ["process"]) => json!([11, 12]),
        ("POST", ["process"]) => json!({"pid": 77}),
        ("GET", ["process", pid]) => process(id(pid)),
        ("GET", ["window", "active"]) => window(5),
        ("GET", ["window", "by-wid", wid]) => window(id(wid)),
        ("GET", ["monitor"]) => json!([1, 2]),
        ("GET", ["monitor", _, "info"]) => {
            json!({"bounds": bounds, "workArea": bounds, "scale": 1.5, "isPrimary": true})
        }
        ("POST", ["file"]) => {
            let files = body.as_array().into_iter().flatten();
            files
                .map(|f| json!({"path": format!("/pc/{}", f["path"].as_str().unwrap_or_default()), "size": f["size"]}))
                .collect()
        }
        ("GET", _) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::NO_CONTENT.into_response(),
    };
    axum::Json(json).into_response()
}

/// Process 11 has windows 110 and 111. Process 99 has none.
fn process(pid: i64) -> Value {
    let wids = if pid == 99 { vec![] } else { vec![pid * 10, pid * 10 + 1] };
    json!({
        "pid": pid, "parentPid": 1, "path": "C:\\l2.exe", "isElevated": false, "threadCount": 3, "wids": wids,
        "memory": {"workingSetSize": 1, "peakWorkingSetSize": 2, "privateUsage": 3, "pageFileUsage": 4},
        "times": {"creationTime": 133_000_000_000_000_000_i64, "kernelTime": 5, "userTime": 6},
    })
}
