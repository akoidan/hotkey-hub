use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use reqwest::Method;

use crate::dtos::{CreateProcessResponse, LaunchExeRequest, ProcessResponse};
use crate::http_client::HttpClient;
use crate::http_client::RequestOptions;

pub struct ProcessService {
    http: Rc<HttpClient>,
}

impl ProcessService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn get_process_info(&self, client: &str, pid: i64) -> Result<ProcessResponse> {
        self.http.get(client, &format!("/process/{pid}")).await
    }

    pub async fn kill_exe_by_pid(&self, client: &str, pid: i64) -> Result<()> {
        self.http.delete(client, &format!("/process/{pid}"), &[]).await
    }

    pub async fn find_pid_by_name(&self, client: &str, name: &str) -> Result<Vec<i64>> {
        let options = RequestOptions::<()> { query: &[("name", name)], ..Default::default() };
        self.http.request(Method::GET, client, "/process", options).await
    }

    pub async fn create_process(
        &self,
        client: &str,
        payload: &LaunchExeRequest,
        timeout: Duration,
    ) -> Result<CreateProcessResponse> {
        let options = RequestOptions { payload: Some(payload), timeout: Some(timeout), query: &[], files: &[] };
        self.http.request(Method::POST, client, "/process", options).await
    }

    pub async fn kill_exe_by_name(&self, client: &str, name: &str) -> Result<()> {
        self.http.delete(client, "/process", &[("name", name)]).await
    }
}
