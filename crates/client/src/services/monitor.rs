use std::rc::Rc;

use anyhow::Result;

use crate::dtos::MonitorInfoResponse;
use crate::http_client::HttpClient;

pub struct MonitorService {
    http: Rc<HttpClient>,
}

impl MonitorService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn get_monitors(&self, client: &str) -> Result<Vec<i64>> {
        self.http.get(client, "/monitor").await
    }

    pub async fn get_monitor_info(&self, client: &str, mid: i64) -> Result<MonitorInfoResponse> {
        self.http.get(client, &format!("/monitor/{mid}/info")).await
    }
}
