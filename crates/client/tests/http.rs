use std::collections::BTreeMap;
use std::time::Duration;

use client::{ClientService, HttpAgent, HttpClient, HttpSettings, KeyPressRequest, with_request_id};
use fake_pc::{Request, Requests};
use serde_json::json;
use tempfile::TempDir;

struct Test {
    client: ClientService,
    requests: Requests,
    folder: TempDir,
    port: u16,
}

fn settings(ips: &[(&str, String)], client_port: u16) -> HttpSettings {
    let ips: BTreeMap<_, _> = ips.iter().map(|(name, ip)| ((*name).to_owned(), ip.clone())).collect();
    HttpSettings { ips, client_port, timeout: Duration::from_millis(200) }
}

async fn setup() -> Test {
    let folder = TempDir::new().unwrap();
    fake_pc::pair(folder.path()).unwrap();
    let requests = Requests::default();
    let port = fake_pc::start("msi", "3.0.0", folder.path(), requests.clone()).await.unwrap();
    let agent = HttpAgent::new(folder.path()).unwrap();
    let ips = [
        ("msi", "127.0.0.1".to_owned()),
        ("own-port", format!("127.0.0.1:{port}")),
        ("wrong", "127.0.0.1:80x".to_owned()),
        ("off", "127.0.0.1:1".to_owned()),
    ];
    Test { client: ClientService::new(HttpClient::new(agent, settings(&ips, port))), requests, folder, port }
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
    let wrong = t.client.keyboard.key_press("wrong", &key("a")).await.unwrap_err();
    assert!(format!("{wrong:#}").starts_with("ips.wrong: Invalid port \"80x\""), "{wrong:#}");
    assert!(error("nope", "a").await.contains("unknown PC \"nope\""));
}

#[tokio::test]
async fn only_talks_to_paired_pcs() {
    let t = setup().await;
    let connect = |folder: &TempDir| {
        let agent = HttpAgent::new(folder.path()).unwrap();
        ClientService::new(HttpClient::new(agent, settings(&[("msi", "127.0.0.1".into())], t.port)))
    };
    let client = connect(&t.folder);
    assert!(t.folder.path().join(client::pc_name() + ".pub").exists());
    client.app.ping("msi", None).await.unwrap();
    // the other PC doesn't know us
    let stranger = TempDir::new().unwrap();
    fake_pc::pair(stranger.path()).unwrap();
    connect(&stranger).app.ping("msi", None).await.unwrap_err();
    // we don't know the other PC
    std::fs::remove_dir_all(t.folder.path().join("pcs")).unwrap();
    let error = connect(&t.folder).app.ping("msi", None).await.unwrap_err().to_string();
    assert!(error.contains("isn't paired"), "{error}");
}

#[tokio::test]
async fn finds_pcs_that_need_pairing() {
    let t = setup().await;
    // a new one every time, because TLS remembers PCs it has talked to
    let needs = async |to: &str| {
        let agent = HttpAgent::new(t.folder.path()).unwrap();
        agent.needs_pairing(to, t.port, Duration::from_secs(2)).await.unwrap()
    };
    assert!(!needs("127.0.0.1").await && !needs("K7QM-2XRD").await);
    assert!(needs("ABCD-EFGH").await);
    // turned off
    assert!(!needs("127.0.0.1:1").await);
    std::fs::remove_dir_all(t.folder.path().join("pcs")).unwrap();
    assert!(needs("127.0.0.1").await && needs(&format!("127.0.0.1:{}", t.port)).await);
}

#[tokio::test]
async fn an_id_needs_a_saved_key() {
    let t = setup().await;
    let agent = HttpAgent::new(t.folder.path()).unwrap();
    let ips = [("home", "ABCD-EFGH".to_owned())];
    let client = ClientService::new(HttpClient::new(agent, settings(&ips, t.port)));
    for pc in ["home", "ABCD-EFGH"] {
        let error = format!("{:#}", client.app.ping(pc, None).await.unwrap_err());
        assert_eq!(error, "ABCD-EFGH isn't paired, run: hotkey-hub --pair ABCD-EFGH");
    }
    assert!(client.app.ping("abcd-efgh", None).await.unwrap_err().to_string().contains("unknown PC"));
}
