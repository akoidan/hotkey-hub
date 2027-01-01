//! Reloads the config when its file is saved.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime};

use tracing::{error, info};

use crate::engine::{Engine, Script};

const INTERVAL: Duration = Duration::from_millis(500);

/// Time and size of every file, nothing if it's missing.
type Files = BTreeMap<PathBuf, Option<(SystemTime, u64)>>;

impl Script {
    /// Never ends. Looks at the files instead of asking the OS for events: editors save in very different ways, and
    /// this works with all of them.
    pub async fn watch(&self) {
        let (mut engine, mut seen) = self.watched();
        let mut changed = None;
        loop {
            tokio::time::sleep(INTERVAL).await;
            let (now_engine, now) = self.watched();
            // a shortcut has loaded another config, or the same one again
            if !Weak::ptr_eq(&engine, &now_engine) {
                (engine, seen, changed) = (now_engine, now, None);
                continue;
            }
            // a helper that was required later
            for (path, file) in &now {
                seen.entry(path.clone()).or_insert(*file);
            }
            if now == seen {
                changed = None;
                continue;
            }
            // the editor can still be writing, or has removed the file to make a new one
            let is_missing = |(path, file): (&PathBuf, &Option<_>)| file.is_none() && seen[path].is_some();
            if now.iter().any(is_missing) || changed.as_ref() != Some(&now) {
                changed = Some(now);
                continue;
            }
            (seen, changed) = (now, None);
            if !engine.upgrade().is_some_and(|engine| engine.reloads_itself()) {
                continue;
            }
            info!("The config has changed, loading it again");
            match self.reload_shortcuts(None, None).await {
                // what was saved during the reload is found with the next look
                Ok(()) => engine = self.watched().0,
                Err(e) => error!("{e:#}. The old shortcuts still work, save the file again when it's fixed"),
            }
        }
    }

    fn watched(&self) -> (Weak<Engine>, Files) {
        let engine = self.engine.borrow();
        let Some(engine) = engine.as_ref() else { return (Weak::new(), Files::new()) };
        let files = engine.files().into_iter().map(|path| {
            let file = std::fs::metadata(&path).and_then(|file| Ok((file.modified()?, file.len())));
            (path, file.ok())
        });
        (Rc::downgrade(engine), files.collect())
    }
}
