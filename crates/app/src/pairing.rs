use std::io::IsTerminal;
use std::sync::Arc;

use anyhow::{Result, ensure};
use client::{HttpAgent, PairingUi, pc_name};
use script::{Answer, PromptService, Question, TerminalUi};

const PORT: u16 = 5000;

/// `--pair`
pub async fn pair(agent: &HttpAgent, to: &str) -> Result<()> {
    ensure!(std::io::stdin().is_terminal(), "--pair asks questions, run it in a terminal");
    client::pair(agent, to, &pc_name(), PORT, &Terminal(PromptService::new(Arc::new(TerminalUi)))).await?;
    Ok(())
}

struct Terminal(PromptService);

impl PairingUi for Terminal {
    async fn password(&self) -> Result<String> {
        let message = "One-time password, the other PC shows it now:".to_owned();
        match self.0.ask(Question::Text { message, initial: None }).await? {
            Answer::Text(password) => Ok(password),
            _ => Ok(String::new()),
        }
    }

    async fn confirm(&self, message: String) -> Result<bool> {
        let answer = self.0.ask(Question::Confirm { message, initial: Some(false) }).await?;
        Ok(matches!(answer, Answer::Confirm(true)))
    }
}
