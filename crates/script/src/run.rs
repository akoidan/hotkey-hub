use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Result, anyhow};
use tokio::task::JoinSet;

tokio::task_local! {
    static RUN: Rc<Run>;
}

/// The context of a running shortcut. Set when a shortcut starts, for each function of `threads` and inside `transaction`.
pub struct Run {
    /// Shown in logs and sent as `x-request-id`: `F9=k3f-th=0-t=msi`.
    pub id: Rc<str>,
    /// Transactions this run is in, so a nested one with the same name doesn't wait for itself.
    pub held: Vec<String>,
    /// Functions started by `threads`. They end with the shortcut.
    pub tasks: Rc<RefCell<JoinSet<()>>>,
}

impl Run {
    pub fn new(key: &str) -> Rc<Self> {
        const LETTERS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let suffix: String = (0..3).map(|_| char::from(LETTERS[rand::random_range(0..LETTERS.len())])).collect();
        Rc::new(Self { id: format!("{key}={suffix}").into(), held: Vec::new(), tasks: Rc::default() })
    }

    pub fn current() -> Result<Rc<Self>> {
        RUN.try_with(Rc::clone)
            .map_err(|_| anyhow!("can only be used inside a shortcut, not while the config is loading"))
    }

    pub fn child(&self, name: &str, held: Option<&str>) -> Rc<Self> {
        let mut all = self.held.clone();
        all.extend(held.map(str::to_owned));
        Rc::new(Self { id: format!("{}-{name}", self.id).into(), held: all, tasks: self.tasks.clone() })
    }

    pub async fn scope<F: Future>(self: Rc<Self>, future: F) -> F::Output {
        client::with_request_id(self.id.clone(), RUN.scope(self, future)).await
    }
}
