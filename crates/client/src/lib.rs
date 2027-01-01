//! Requests to the remote PCs over HTTPS or iroh, and pairing with them.

mod agent;
pub mod color;
mod context;
mod dtos;
mod http_client;
mod iroh_client;
mod multipart;
mod pairing;
mod services;
mod target;

use std::rc::Rc;

pub use agent::HttpAgent;
pub use context::{request_id, with_request_id};
pub use dtos::*;
pub use http_client::{HttpClient, HttpSettings};
pub use pairing::{PairingUi, pair, pc_name};
pub use services::{
    app::AppService,
    file::{FileContent, FileService, FileUpload},
    keyboard::KeyboardService,
    monitor::MonitorService,
    mouse::MouseService,
    process::ProcessService,
    window::WindowService,
};
pub use target::{check_address, check_typed_address, normalize_address};

pub struct ClientService {
    pub app: AppService,
    pub file: FileService,
    pub keyboard: KeyboardService,
    pub monitor: MonitorService,
    pub mouse: MouseService,
    pub process: ProcessService,
    pub window: WindowService,
}

impl ClientService {
    pub fn new(http: HttpClient) -> Self {
        let http = Rc::new(http);
        Self {
            app: AppService::new(http.clone()),
            file: FileService::new(http.clone()),
            keyboard: KeyboardService::new(http.clone()),
            monitor: MonitorService::new(http.clone()),
            mouse: MouseService::new(http.clone()),
            process: ProcessService::new(http.clone()),
            window: WindowService::new(http),
        }
    }
}
