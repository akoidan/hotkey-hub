//! Who this PC is and whom it trusts: keys, IDs, pairing with a one-time password, and TLS without a CA.
//! http-remote-pc-control has the same code for its side, the tests have the same values.

mod id;
mod key;
mod key_folder;
mod password;
mod tls;

pub use id::{Id, is_fingerprint};
pub use key::{PrivateKey, PublicKey};
pub use key_folder::KeyFolder;
pub use password::{Role, SharedSecret, Spake};
pub use tls::{CheckServer, HUB_PROTOCOL, client_config};
