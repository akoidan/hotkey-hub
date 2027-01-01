use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Result, ensure};
use client::{HttpAgent, HttpSettings, PairingUi, pc_name};
use tokio::task::JoinSet;
use tracing::info;

use crate::prompt::{Answer, PromptService, Question};

/// Asks the user for everything that's needed. `to` is an ID or an address, `port` is for addresses without one.
pub async fn pair(agent: &HttpAgent, prompts: &PromptService, to: &str, port: u16) -> Result<()> {
    client::check_typed_address(to)?;
    // before the other PC asks its user
    ensure!(prompts.can_ask(), "{to} isn't paired. Pairing asks questions, run hotkey-hub --pair {to} in a terminal");
    client::pair(agent, to, &pc_name(), port, &Terminal(prompts)).await?;
    Ok(())
}

/// Checks all PCs at once, but pairs one after another: there is only one terminal.
pub async fn pair_unknown(
    agent: &HttpAgent,
    prompts: &PromptService,
    settings: &HttpSettings,
    timeout: Duration,
) -> Result<()> {
    let port = settings.client_port;
    let mut checks = JoinSet::new();
    for (name, address) in settings.ips.clone() {
        let agent = agent.clone();
        checks.spawn_local(async move {
            let unknown = agent.needs_pairing(&address, port, timeout).await?;
            anyhow::Ok(unknown.then_some((name, address)))
        });
    }
    let mut unknown = BTreeMap::new();
    while let Some(check) = checks.join_next().await {
        unknown.extend(check??);
    }
    for (name, address) in unknown {
        // it can be the same PC as one before
        if agent.needs_pairing(&address, port, timeout).await? {
            info!("{name} ({address}) isn't paired yet");
            pair(agent, prompts, &address, port).await?;
        }
    }
    Ok(())
}

struct Terminal<'a>(&'a PromptService);

impl PairingUi for Terminal<'_> {
    async fn password(&self) -> Result<String> {
        let message = "One-time password, the other PC shows it now:".to_owned();
        match self.0.ask(Question::Text { message, initial: None }).await? {
            Answer::Text(password) => Ok(password),
            _ => Ok(String::new()),
        }
    }

    async fn confirm(&self, message: String, default: bool) -> Result<bool> {
        let answer = self.0.ask(Question::Confirm { message, initial: Some(default) }).await?;
        Ok(matches!(answer, Answer::Confirm(true)))
    }
}
