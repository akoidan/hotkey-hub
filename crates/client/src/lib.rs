//! HTTPS requests to the remote PCs.

mod cert;
pub mod color;
mod context;
mod dtos;
mod http_client;
mod multipart;
mod services;

use std::rc::Rc;

pub use cert::CertService;
pub use context::{request_id, with_request_id};
pub use dtos::*;
pub use http_client::{HttpClient, HttpSettings};
pub use services::{
    app::AppService,
    file::{FileContent, FileService, FileUpload},
    keyboard::KeyboardService,
    monitor::MonitorService,
    mouse::MouseService,
    process::ProcessService,
    window::WindowService,
};

/// Connections with our certificates, shared by all configs.
pub type HttpAgent = reqwest::Client;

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
