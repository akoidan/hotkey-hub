use client::color::yellow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use tokio::sync::oneshot;
use tracing::{debug, info};

/// Named locks of `transaction`. One runs, the others wait by priority, then in the order they came.
#[derive(Default)]
pub struct Locks {
    groups: RefCell<HashMap<String, Group>>,
    next_id: Cell<u64>,
}

struct Group {
    owner: u64,
    waiting: Vec<Waiter>,
}

struct Waiter {
    id: u64,
    priority: i64,
    wake: oneshot::Sender<()>,
}

/// Finishes the transaction when dropped: also after an error, a pause, or while still waiting.
pub struct TransactionGuard {
    locks: Rc<Locks>,
    group: String,
    id: u64,
}

impl Drop for TransactionGuard {
    fn drop(&mut self) {
        self.locks.finish_transaction(&self.group, self.id);
    }
}

impl Locks {
    pub fn new_transaction_id(&self) -> u64 {
        self.next_id.replace(self.next_id.get() + 1)
    }

    pub async fn start_transaction(self: &Rc<Self>, group: &str, id: u64, priority: i64) -> TransactionGuard {
        let guard = TransactionGuard { locks: self.clone(), group: group.to_owned(), id };
        let turn = self.enter(group, id, priority);
        if let Some(turn) = turn {
            info!("Waiting for another transaction {} to finish", yellow(group));
            // the sender is only dropped together with this waiter
            let _ = turn.await;
        }
        debug!("Transaction {} started", yellow(group));
        guard
    }

    /// Returns nothing if the lock is free.
    fn enter(&self, group: &str, id: u64, priority: i64) -> Option<oneshot::Receiver<()>> {
        let mut groups = self.groups.borrow_mut();
        let Some(state) = groups.get_mut(group) else {
            groups.insert(group.to_owned(), Group { owner: id, waiting: Vec::new() });
            return None;
        };
        let (wake, turn) = oneshot::channel();
        let position = state.waiting.partition_point(|waiter| waiter.priority <= priority);
        state.waiting.insert(position, Waiter { id, priority, wake });
        Some(turn)
    }

    pub fn finish_transaction(&self, group: &str, id: u64) {
        let mut groups = self.groups.borrow_mut();
        let Some(state) = groups.get_mut(group) else { return };
        if state.owner != id {
            state.waiting.retain(|waiter| waiter.id != id);
        } else if state.waiting.is_empty() {
            groups.remove(group);
        } else {
            let next = state.waiting.remove(0);
            state.owner = next.id;
            let _ = next.wake.send(());
        }
    }
}
