use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use reqwest::Method;

use crate::dtos::PingResponse;
use crate::http_client::HttpClient;
use crate::http_client::RequestOptions;

pub struct AppService {
    http: Rc<HttpClient>,
}

impl AppService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn ping(&self, client: &str, timeout: Option<Duration>) -> Result<PingResponse> {
        self.http.connect(client).await?;
        self.http
            .request(Method::GET, client, "/app/ping", RequestOptions::<()> { timeout, ..Default::default() })
            .await
    }
}
