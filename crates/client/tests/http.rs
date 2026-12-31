use std::collections::BTreeMap;
use std::time::Duration;

use client::{CertService, ClientService, HttpClient, HttpSettings, KeyPressRequest, with_request_id};
use fake_pc::{Request, Requests};
use serde_json::json;
use tempfile::TempDir;

struct Test {
    client: ClientService,
    requests: Requests,
    certificates: TempDir,
    port: u16,
}

fn settings(ips: &[(&str, String)], client_port: u16) -> HttpSettings {
    let ips: BTreeMap<_, _> = ips.iter().map(|(name, ip)| ((*name).to_owned(), ip.clone())).collect();
    HttpSettings { ips, client_port, timeout: Duration::from_millis(200) }
}

async fn setup() -> Test {
    let certificates = TempDir::new().unwrap();
    fake_pc::create_certificates(certificates.path()).unwrap();
    let requests = Requests::default();
    let port = fake_pc::start("msi", "3.0.0", certificates.path(), requests.clone()).await.unwrap();
    let agent = CertService::new(certificates.path().to_owned()).http_agent().unwrap();
    let ips = [
        ("msi", "127.0.0.1".to_owned()),
        ("own-port", format!("127.0.0.1:{port}")),
        ("wrong", "127.0.0.1:80x".to_owned()),
        ("off", "127.0.0.1:1".to_owned()),
    ];
    Test { client: ClientService::new(HttpClient::new(agent, settings(&ips, port))), requests, certificates, port }
}

fn key(key: &str) -> KeyPressRequest {
    KeyPressRequest { keys: vec![key.to_owned()], hold_keys: vec![], duration: None }
}

#[tokio::test]
async fn sends_payload_request_id_and_query() {
    let t = setup().await;
    with_request_id("F9=abc".into(), t.client.keyboard.key_press("msi", &key("a"))).await.unwrap();
    assert_eq!(t.client.process.find_pid_by_name("own-port", "a b&c").await.unwrap(), [11, 12]);
    let request = |method: &str, url: &str, body, id: &str| Request {
        pc: "msi".into(),
        method: method.into(),
        url: url.into(),
        body,
        request_id: id.into(),
    };
    let expected = [
        request("POST", "/keyboard/key-press", json!({"keys": ["a"], "holdKeys": []}), "F9=abc"),
        request("GET", "/process?name=a+b%26c", json!(null), ""),
    ];
    assert_eq!(*t.requests.lock().unwrap(), expected);
}

#[tokio::test]
async fn errors_explain_what_failed() {
    let t = setup().await;
    let error = async |pc: &str, k: &str| t.client.keyboard.key_press(pc, &key(k)).await.unwrap_err().to_string();
    let port = t.port;
    assert_eq!(
        error("msi", "f13").await,
        format!(
            "POST:msi:500 https://127.0.0.1:{port}/keyboard/key-press  {{\"keys\":[\"f13\"],\"holdKeys\":[]}} ==>> broken key"
        )
    );
    assert!(error("msi", "f14").await.contains("Request timed out after 200ms"));
    assert!(error("off", "a").await.starts_with("POST:off:FAIL https://127.0.0.1:1/keyboard/key-press"));
    assert!(error("wrong", "a").await.contains("Invalid port in ips.wrong"));
    assert!(error("nope", "a").await.contains("unknown PC \"nope\""));
}

#[tokio::test]
async fn only_accepts_pcs_with_our_certificates() {
    let t = setup().await;
    let other = TempDir::new().unwrap();
    fake_pc::create_certificates(other.path()).unwrap();
    let connect = |certificates: &TempDir| {
        let agent = CertService::new(certificates.path().to_owned()).http_agent().unwrap();
        ClientService::new(HttpClient::new(agent, settings(&[("msi", "127.0.0.1".into())], t.port)))
    };
    connect(&t.certificates).app.ping("msi", None).await.unwrap();
    let error = connect(&other).app.ping("msi", None).await.unwrap_err().to_string();
    assert!(error.contains("certificate mismatch"), "{error}");
    let missing = CertService::new("nowhere".into()).http_agent().unwrap_err();
    assert!(missing.to_string().contains("ca-cert.pem"));
}
