use std::rc::Rc;

use anyhow::Result;

use crate::dtos::{KeyPressRequest, SetKeyboardLayoutRequest, TypeTextRequest};
use crate::http_client::HttpClient;

pub struct KeyboardService {
    http: Rc<HttpClient>,
}

impl KeyboardService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn key_press(&self, client: &str, payload: &KeyPressRequest) -> Result<()> {
        self.http.post(client, "/keyboard/key-press", payload).await
    }

    pub async fn type_text(&self, client: &str, payload: &TypeTextRequest) -> Result<()> {
        self.http.post(client, "/keyboard/type-text", payload).await
    }

    pub async fn set_layout(&self, client: &str, payload: &SetKeyboardLayoutRequest) -> Result<()> {
        self.http.post(client, "/keyboard/set-layout", payload).await
    }
}
