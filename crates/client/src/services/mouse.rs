use std::rc::Rc;

use anyhow::Result;

use crate::dtos::{MouseClickRequest, MouseMoveHumanRequest, MousePosition};
use crate::http_client::HttpClient;

pub struct MouseService {
    http: Rc<HttpClient>,
}

impl MouseService {
    pub(crate) fn new(http: Rc<HttpClient>) -> Self {
        Self { http }
    }

    pub async fn move_left_click(&self, client: &str, payload: &MousePosition) -> Result<()> {
        self.http.post(client, "/mouse/move-left-click", payload).await
    }

    pub async fn mouse_move_human(&self, client: &str, payload: &MouseMoveHumanRequest) -> Result<()> {
        self.http.post(client, "/mouse/move-human", payload).await
    }

    pub async fn click(&self, client: &str, payload: &MouseClickRequest) -> Result<()> {
        self.http.post(client, "/mouse/click", payload).await
    }
}
