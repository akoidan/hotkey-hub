use std::rc::Rc;

use anyhow::Result;
use reqwest::Method;
use serde::de::IgnoredAny;

use crate::dtos::{GetWindowResponse, SetWindowPropertiesRequest};
use crate::http_client::HttpClient;
use crate::http_client::RequestOptions;

pub struct WindowService {
    http: Rc<HttpClient>,
}

impl WindowService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn get_window_info(&self, client: &str, wid: i64) -> Result<GetWindowResponse> {
        self.http.get(client, &format!("/window/by-wid/{wid}")).await
    }

    pub async fn set_window_properties(
        &self,
        client: &str,
        wid: i64,
        payload: &SetWindowPropertiesRequest,
    ) -> Result<()> {
        self.http.patch(client, &format!("/window/by-wid/{wid}"), payload).await
    }

    pub async fn get_active_window_info(&self, client: &str) -> Result<GetWindowResponse> {
        self.http.get(client, "/window/active").await
    }

    pub async fn set_window_active(&self, client: &str, wid: i64) -> Result<()> {
        let options = RequestOptions::<()>::default();
        self.http
            .request(Method::POST, client, &format!("/window/by-wid/{wid}/focus"), options)
            .await
            .map(|_: IgnoredAny| ())
    }
}
