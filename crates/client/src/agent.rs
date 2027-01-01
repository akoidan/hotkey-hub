use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use identity::{CheckServer, KeyFolder, PrivateKey, PublicKey};
use tracing::warn;

use crate::color::yellow;
use crate::iroh_client::IrohClient;
use crate::pairing::pc_name;
use crate::target::Target;

/// Connections with our key to the PCs in the `pcs` folder. Shared by all configs.
#[derive(Clone)]
pub struct HttpAgent {
    pub(crate) https: reqwest::Client,
    pub(crate) iroh: IrohClient,
    pub(crate) pcs: Arc<KeyFolder>,
    key: PrivateKey,
}

impl HttpAgent {
    /// `dir` has `private.key`, which is made if it's missing, the public key as `<name of this PC>.pub`, and `pcs`.
    pub fn new(dir: &Path) -> Result<Self> {
        let key = PrivateKey::load_or_create(&dir.join("private.key"))?;
        // for people who don't use --pair, they copy it to the other PC
        if let Err(e) = KeyFolder::new(dir.to_owned()).update(&pc_name(), &key.public_key()?) {
            warn!("Unable to save the public key of this PC: {e:#}");
        }
        let pcs = Arc::new(KeyFolder::new(dir.join("pcs")));
        if pcs.is_empty()? && dir.join("certs").exists() {
            warn!(
                "Certificates in {} aren't used anymore. Pair with every PC once: hotkey-hub --pair <ID or address>",
                yellow(dir.join("certs").display())
            );
        }
        let trusted = pcs.clone();
        let https = https_client(&key, Arc::new(move |server| trusted.name_of(&server).is_ok_and(|id| id.is_some())))?;
        Ok(Self { https, iroh: IrohClient::new(key.clone()), pcs, key })
    }

    pub fn public_key(&self) -> Result<PublicKey> {
        self.key.public_key()
    }

    /// Names of the files in `pcs`.
    pub fn paired_ids(&self) -> Result<Vec<String>> {
        if self.pcs.is_empty()? {
            return Ok(Vec::new());
        }
        let files = std::fs::read_dir(self.pcs.dir())?.filter_map(|file| Some(file.ok()?.path()));
        let keys = files.filter(|path| path.extension().is_some_and(|extension| extension == "pub"));
        let names = keys.filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()));
        let mut ids: Vec<_> = names.filter(|name| Target::parse_id(name).is_some()).collect();
        ids.sort();
        Ok(ids)
    }

    /// Asks the PC if it's an address. False if it doesn't answer: nobody knows then, and it can't be paired now.
    pub async fn needs_pairing(&self, to: &str, port: u16, timeout: Duration) -> Result<bool> {
        let target = Target::parse(to, port)?;
        if let Target::Id(id) = &target {
            return Ok(self.pcs.get(&id.to_string())?.is_none());
        }
        let request = self.https.get(format!("{}/app/ping", target.url())).timeout(timeout);
        Ok(match request.send().await {
            // it doesn't know this PC
            Ok(response) => response.status() == reqwest::StatusCode::UNAUTHORIZED,
            Err(error) => is_unknown_pc(&error),
        })
    }

    /// Talks to any PC and remembers its key. Only for pairing.
    pub(crate) fn untrusting(&self) -> Result<(reqwest::Client, Arc<Mutex<Option<PublicKey>>>)> {
        let seen = Arc::new(Mutex::new(None::<PublicKey>));
        let remember = seen.clone();
        let check: CheckServer = Arc::new(move |server| {
            let mut seen = remember.lock().unwrap_or_else(PoisonError::into_inner);
            // the same PC in all steps
            *seen.get_or_insert_with(|| server.clone()) == server
        });
        Ok((https_client(&self.key, check)?, seen))
    }
}

/// Its key isn't in `pcs`.
pub(crate) fn is_unknown_pc(error: &reqwest::Error) -> bool {
    root_cause(error).contains("UnknownIssuer")
}

/// `reqwest` only says "error sending request", the reason is at the end of the chain.
pub(crate) fn root_cause(error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

fn https_client(key: &PrivateKey, check: CheckServer) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(identity::client_config(key, check)?)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // a new connection for every request: the PC closes idle ones at any moment
        .pool_max_idle_per_host(0)
        .build()?)
}
