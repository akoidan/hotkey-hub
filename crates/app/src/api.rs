//! `POST /reload` on localhost, and the client for it.

use std::net::Ipv4Addr;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_file: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variables_file: Option<PathBuf>,
}

impl ReloadRequest {
    fn is_empty(&self) -> bool {
        self.config_file.is_none() && self.variables_file.is_none()
    }
}

#[derive(Serialize, Deserialize)]
struct Failure {
    message: String,
}

/// The reload itself runs where the scripts are, so it's sent there with a place for the answer.
pub type Reload = (ReloadRequest, oneshot::Sender<Result<()>>);

pub async fn serve(port: u16, reloads: mpsc::UnboundedSender<Reload>) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .with_context(|| format!("Unable to start the api server at port {port}"))?;
    let router = Router::new().route("/reload", post(reload)).with_state(reloads);
    tokio::spawn(async move { axum::serve(listener, router).await });
    Ok(())
}

async fn reload(
    State(reloads): State<mpsc::UnboundedSender<Reload>>,
    body: Result<Json<ReloadRequest>, JsonRejection>,
) -> Response {
    let result = async {
        let Json(request) = body?;
        if request.is_empty() {
            bail!("At least one of configFile or variablesFile must be provided");
        }
        let (answer, done) = oneshot::channel();
        reloads.send((request, answer))?;
        done.await?
    };
    match result.await {
        Ok(()) => StatusCode::CREATED.into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(Failure { message: format!("{e:#}") })).into_response(),
    }
}

/// Tries to take the port instead of connecting to it: Windows needs 2 seconds to refuse a connection.
pub async fn is_port_open(port: u16) -> bool {
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
    matches!(taken, Err(e) if e.kind() == std::io::ErrorKind::AddrInUse)
}

/// Tells the hotkey-hub that is already running to load other files.
pub async fn send_reload(port: u16, request: &ReloadRequest) -> Result<()> {
    if request.is_empty() {
        bail!("hotkey-hub is already running at port {port}");
    }
    let http = reqwest::Client::builder().no_proxy().build()?;
    let response = http.post(format!("http://127.0.0.1:{port}/reload")).json(request).send().await?;
    if response.status().is_success() {
        return Ok(());
    }
    let text = response.text().await?;
    let reason = serde_json::from_str::<Failure>(&text).map_or(text, |f| f.message);
    bail!("Unable to apply new configuration. {reason}")
}
