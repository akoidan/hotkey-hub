use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use identity::{CheckServer, Id, KeyFolder, PrivateKey, PublicKey};
use tracing::warn;

use crate::color::yellow;
use crate::iroh_client::IrohClient;
use crate::pairing::pc_name;

/// Connections with our key to the PCs in the `pcs` folder. Shared by all configs.
#[derive(Clone)]
pub struct HttpAgent {
    pub(crate) https: reqwest::Client,
    pub(crate) iroh: IrohClient,
    pub(crate) pcs: Arc<KeyFolder>,
    key: PrivateKey,
}

/// Where a command goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// Over HTTPS, with a port.
    Address(String),
    /// Over iroh.
    Id(Id),
}

impl Target {
    /// Only the exact form is an ID, everything else is an address.
    pub(crate) fn parse_id(text: &str) -> Option<Id> {
        text.parse::<Id>().ok().filter(|id| id.to_string() == text)
    }

    pub(crate) fn url(&self) -> String {
        match self {
            Self::Address(address) => format!("https://{address}"),
            Self::Id(id) => format!("iroh://{id}"),
        }
    }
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

    /// Only IDs. Nobody can know which PC answers at an address.
    pub fn needs_pairing(&self, address: &str) -> Result<bool> {
        Target::parse_id(address).map_or(Ok(false), |id| Ok(self.pcs.get(&id.to_string())?.is_none()))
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

fn https_client(key: &PrivateKey, check: CheckServer) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(identity::client_config(key, check)?)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // a new connection for every request: the PC closes idle ones at any moment
        .pool_max_idle_per_host(0)
        .build()?)
}
