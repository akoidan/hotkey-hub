use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use identity::{Id, PublicKey, Role, Spake};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::info;

use crate::agent::{HttpAgent, Target};
use crate::color::green;
use crate::iroh_client::{Once, expect_success};

const REQUEST: Duration = Duration::from_secs(10);
/// The user of the other PC has a minute to accept.
const ACCEPT: Duration = Duration::from_secs(75);
const TRIES: u32 = 3;

/// What the user has to do during pairing.
#[allow(async_fn_in_trait)] // everything is on one thread
pub trait PairingUi {
    async fn password(&self) -> Result<String>;
    /// `default` is the answer for just pressing Enter.
    async fn confirm(&self, question: String, default: bool) -> Result<bool>;
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectResponse {
    one_time_password: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcceptResponse {
    id: AnswerId,
    public_key: String,
    proof: Option<String>,
}

/// Checked while it's read, it becomes the name of a file.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct AnswerId(Id);

impl TryFrom<String> for AnswerId {
    type Error = anyhow::Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse().map(Self)
    }
}

enum Way {
    Https(reqwest::Client, String),
    Iroh(Once, reqwest::Client, Id),
}

impl Way {
    async fn post(&self, path: &str, body: &Value, timeout: Duration) -> Result<(u16, String)> {
        let exchange = async {
            match self {
                Self::Https(client, address) => {
                    let response = client.post(format!("https://{address}{path}")).json(body).send().await?;
                    Ok((response.status().as_u16(), response.text().await?))
                }
                Self::Iroh(once, client, id) => {
                    once.send(client.post(format!("http://{id}{path}")).json(body).build()?).await
                }
            }
        };
        tokio::time::timeout(timeout, exchange).await.context("The PC doesn't answer")?
    }
}

/// Both PCs save the key of each other. `to` is an ID or an address, `name` is how the other PC calls this one.
pub async fn pair(agent: &HttpAgent, to: &str, name: &str, port: u16, ui: &impl PairingUi) -> Result<Id> {
    let own_key = agent.public_key()?;
    let (client, seen) = agent.untrusting()?;
    // also k7qm2xrd: it's typed by hand here
    let wanted = Target::parse_id(&to.to_ascii_uppercase()).or_else(|| match to.contains(['.', ':']) {
        true => None,
        false => to.parse().ok(),
    });
    let (way, server_key) = match &wanted {
        Some(id) => {
            info!("Looking for {}", green(id));
            let key = id.key()?.public_key()?;
            let once = agent.iroh.connect_once(&key).await.with_context(|| {
                format!(
                    "Unable to find {id}. Is http-remote-pc-control running there, with pairing and iroh turned on?"
                )
            })?;
            (Way::Iroh(once, client, id.clone()), Some(key))
        }
        None => {
            let address = if to.contains(':') { to.to_owned() } else { format!("{to}:{port}") };
            (Way::Https(client, address), None)
        }
    };
    let start = async || {
        let answer = way.post("/connect", &json!({"name": name}), REQUEST).await;
        let answer = expect_success(answer.with_context(|| format!("Unable to connect to {to}"))?)?;
        serde_json::from_str::<ConnectResponse>(&answer).with_context(|| format!("{to} sent {answer}"))
    };
    let first = start().await?;
    // the key of this connection, over HTTPS it's already the permanent one
    let connection_key = match server_key {
        Some(key) => key,
        None => seen.lock().ok().and_then(|seen| seen.clone()).context("No key from the PC")?,
    };

    let (answer, secret) = if first.one_time_password {
        let mut tries = 0;
        loop {
            let password = ui.password().await?;
            let password: String = password.chars().filter(|c| !c.is_whitespace()).collect();
            let (spake, message) = Spake::start(Role::Hub, &password, &own_key, &connection_key);
            let answer = way.post("/connect/password", &json!({"message": to_hex(&message)}), REQUEST).await?;
            let answer: Value = serde_json::from_str(&expect_success(answer)?)?;
            let secret = spake.finish(&from_hex(answer["message"].as_str().unwrap_or_default())?)?;
            info!("Checking the password, the other PC may ask its user to accept");
            let proof = to_hex(&secret.proof(Role::Hub, &own_key));
            let (status, body) = way.post("/connect/accept", &json!({"proof": proof}), ACCEPT).await?;
            tries += 1;
            if status == 401 && tries < TRIES {
                info!("Wrong one-time password");
                continue;
            }
            break (expect_success((status, body))?, Some(secret));
        }
    } else {
        let own = green(own_key.fingerprint());
        info!("Accept this PC on the other one. It should show {} [{own}]", green(name));
        (expect_success(way.post("/connect/accept", &json!({}), ACCEPT).await?)?, None)
    };

    let answer: AcceptResponse = serde_json::from_str(&answer).with_context(|| format!("{to} sent {answer}"))?;
    let (id, key) = (answer.id.0, PublicKey::from_pem(&answer.public_key)?);
    if let Some(wanted) = &wanted {
        ensure!(*wanted == id, "{wanted} says that it's {id}");
    } else {
        ensure!(connection_key == key, "{to} sent another key than it uses");
    }
    if let Some(secret) = &secret {
        let proof = from_hex(answer.proof.as_deref().unwrap_or_default())?;
        ensure!(secret.is_right(Role::Remote, &key, &proof), "{to} doesn't know the one-time password, it's a fake");
    }
    // an unreadable file is replaced as well
    let replaces = agent.pcs.get(&id.to_string()).map_or(true, |old| old.is_some_and(|old| old != key));
    if secret.is_none() || replaces {
        let warning = if replaces { " Its key has changed since the last pairing." } else { "" };
        let question = format!("Does {id} show the fingerprint {}?{warning}", key.fingerprint());
        // another key than last time can be a fake PC, that needs a real decision
        if !ui.confirm(question, !replaces).await? {
            bail!("Not paired. Delete allowed/{name}.pub on {id} if you don't know who accepted");
        }
    }
    agent.pcs.save(&id.to_string(), &key)?;
    info!("Paired with {}, its key is saved in {}", green(&id), agent.pcs.dir().display());
    Ok(id)
}

/// Name of this PC, only with letters that the other one accepts.
pub fn pc_name() -> String {
    let name = std::env::var("COMPUTERNAME").or_else(|_| std::fs::read_to_string("/etc/hostname")).unwrap_or_default();
    let valid = |c: char| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' };
    let name: String = name.trim().to_lowercase().chars().map(valid).take(64).collect();
    if name.is_empty() { "hotkey-hub".to_owned() } else { name }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Result<Vec<u8>> {
    let digits = text.chars().map(|c| c.to_digit(16).and_then(|digit| u8::try_from(digit).ok()));
    let digits: Vec<u8> = digits.collect::<Option<_>>().with_context(|| format!("Wrong hex {text}"))?;
    Ok(digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or_default()).collect())
}
