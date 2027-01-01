use anyhow::{Result, ensure};
use client::{HttpAgent, PairingUi, pc_name};
use tracing::info;

use crate::prompt::{Answer, PromptService, Question};

const PORT: u16 = 5000;

/// Asks the user for everything that's needed. `to` is an ID or an address.
pub async fn pair(agent: &HttpAgent, prompts: &PromptService, to: &str) -> Result<()> {
    // before the other PC asks its user
    ensure!(prompts.can_ask(), "{to} isn't paired. Pairing asks questions, run hotkey-hub --pair {to} in a terminal");
    client::pair(agent, to, &pc_name(), PORT, &Terminal(prompts)).await?;
    Ok(())
}

/// One after another, there is only one terminal.
pub async fn pair_unknown(
    agent: &HttpAgent,
    prompts: &PromptService,
    ips: impl Iterator<Item = (&String, &String)>,
) -> Result<()> {
    for (name, address) in ips {
        if agent.needs_pairing(address)? {
            info!("{name} ({address}) isn't paired yet");
            pair(agent, prompts, address).await?;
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
