//! Prompts: ask the user in the terminal of this app
//!
//! One prompt at a time: asking while another one is open is an error. Esc and Ctrl+C are errors too.

use std::cell::RefCell;
use std::io::{self, IsTerminal};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use client::Num;
use requestty::OnEsc;
use requestty::prompt::backend::get_backend;
use requestty::prompt::events::{CrosstermEvents, EventIterator, KeyEvent};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::api::{Api, Ctx, Returned};

pub enum Question {
    Select { message: String, choices: Vec<String> },
    Multiselect { message: String, choices: Vec<String> },
    Text { message: String, initial: Option<String> },
    Password { message: String },
    Number { message: String, initial: Option<f64> },
    Confirm { message: String, initial: Option<bool> },
}

#[derive(Debug)]
pub enum Answer {
    Index(usize),
    Indexes(Vec<usize>),
    Text(String),
    Number(f64),
    Confirm(bool),
}

/// Runs on its own thread, because reading the keyboard blocks. Has to return soon after `stop` is cancelled.
pub trait PromptUi: Send + Sync {
    fn ask(&self, question: Question, stop: &CancellationToken) -> Result<Answer>;

    /// A service has no terminal.
    fn can_ask(&self) -> bool {
        true
    }
}

pub struct PromptService {
    ui: Arc<dyn PromptUi>,
    terminal: Arc<Mutex<()>>,
    active: RefCell<Option<CancellationToken>>,
}

impl PromptService {
    pub fn new(ui: Arc<dyn PromptUi>) -> Self {
        Self { ui, terminal: Arc::default(), active: RefCell::default() }
    }

    pub fn can_ask(&self) -> bool {
        self.ui.can_ask()
    }

    /// Dropping the future closes the prompt.
    pub async fn ask(&self, question: Question) -> Result<Answer> {
        let closing = self.active.borrow().as_ref().is_some_and(CancellationToken::is_cancelled);
        let terminal = match self.terminal.clone().try_lock_owned() {
            Ok(terminal) => terminal,
            Err(_) if closing => self.terminal.clone().lock_owned().await,
            Err(_) => bail!("another prompt is already open"),
        };
        let stop = CancellationToken::new();
        self.active.replace(Some(stop.clone()));
        let _close = stop.clone().drop_guard();
        let ui = self.ui.clone();
        tokio::task::spawn_blocking(move || {
            let _terminal = terminal;
            ui.ask(question, &stop)
        })
        .await?
    }

    pub async fn select(&self, message: String, choices: &[String]) -> Result<usize> {
        if choices.is_empty() {
            bail!("there is nothing to choose from");
        }
        match self.ask(Question::Select { message, choices: choices.to_vec() }).await? {
            Answer::Index(i) if i < choices.len() => Ok(i),
            other => bail!("unexpected answer {other:?}"),
        }
    }
}

pub struct TerminalUi;

/// The real keyboard, but gives up when the shortcut is stopped.
struct Keyboard<'a> {
    stop: &'a CancellationToken,
    events: CrosstermEvents,
}

impl EventIterator for Keyboard<'_> {
    fn next_event(&mut self) -> io::Result<KeyEvent> {
        while !self.stop.is_cancelled() {
            if crossterm::event::poll(Duration::from_millis(50))? {
                return self.events.next_event();
            }
        }
        Err(io::Error::other("stopped"))
    }
}

impl PromptUi for TerminalUi {
    fn can_ask(&self) -> bool {
        io::stdin().is_terminal()
    }

    fn ask(&self, question: Question, stop: &CancellationToken) -> Result<Answer> {
        use requestty::Question as Q;
        const NAME: &str = "answer";
        // Esc does nothing by default
        let esc = OnEsc::Terminate;
        let question = match question {
            Question::Select { message, choices } => {
                Q::select(NAME).message(message).choices(choices).on_esc(esc).build()
            }
            Question::Multiselect { message, choices } => {
                Q::multi_select(NAME).message(message).choices(choices).on_esc(esc).build()
            }
            Question::Text { message, initial } => {
                Q::input(NAME).message(message).default(initial.unwrap_or_default()).on_esc(esc).build()
            }
            Question::Password { message } => Q::password(NAME).message(message).mask('*').on_esc(esc).build(),
            Question::Number { message, initial } => {
                let question = Q::float(NAME).message(message).on_esc(esc);
                match initial {
                    Some(initial) => question.default(initial).build(),
                    None => question.build(),
                }
            }
            Question::Confirm { message, initial } => {
                Q::confirm(NAME).message(message).default(initial.unwrap_or(false)).on_esc(esc).build()
            }
        };
        let mut keyboard = Keyboard { stop, events: CrosstermEvents::new() };
        let answer = requestty::prompt_one_with(question, &mut get_backend(io::stdout().lock()), &mut keyboard)
            .map_err(|_| anyhow!("the prompt was cancelled"))?;
        Ok(match answer {
            requestty::Answer::ListItem(item) => Answer::Index(item.index),
            requestty::Answer::ListItems(items) => Answer::Indexes(items.iter().map(|i| i.index).collect()),
            requestty::Answer::String(text) => Answer::Text(text),
            requestty::Answer::Float(number) => Answer::Number(number),
            requestty::Answer::Bool(yes) => Answer::Confirm(yes),
            other => bail!("unexpected answer {other:?}"),
        })
    }
}

pub fn register(api: &Api) -> Result<()> {
    api.add("promptSelect", prompt_select)?;
    api.add("promptMultiselect", prompt_multiselect)?;
    api.add("promptText", prompt_text)?;
    api.add("promptPassword", prompt_password)?;
    api.add("promptNumber", prompt_number)?;
    api.add("promptConfirm", prompt_confirm)
}

/// Pick one: `local pc = promptSelect("Which PC?", {"msi", "asus"})`
///
/// # Returns
/// `selected`
async fn prompt_select(ctx: Ctx, (message, choices): (String, Vec<String>)) -> Result<String> {
    let selected = ctx.prompts.select(message, &choices).await?;
    Ok(choices[selected].clone())
}

/// Pick any number of items.
///
/// # Returns
/// `selected`
async fn prompt_multiselect(ctx: Ctx, (message, choices): (String, Vec<String>)) -> Result<Vec<String>> {
    match ctx.prompts.ask(Question::Multiselect { message, choices: choices.clone() }).await? {
        Answer::Indexes(all) => Ok(all.iter().filter_map(|i| choices.get(*i).cloned()).collect()),
        other => bail!("unexpected answer {other:?}"),
    }
}

/// Asks for a line of text.
async fn prompt_text(ctx: Ctx, (message, initial): (String, Option<String>)) -> Result<String> {
    match ctx.prompts.ask(Question::Text { message, initial }).await? {
        Answer::Text(text) => Ok(text),
        other => bail!("unexpected answer {other:?}"),
    }
}

/// Asks for a line of text and shows `*` instead of it.
async fn prompt_password(ctx: Ctx, message: String) -> Result<String> {
    match ctx.prompts.ask(Question::Password { message }).await? {
        Answer::Text(text) => Ok(text),
        other => bail!("unexpected answer {other:?}"),
    }
}

/// Asks for a number.
async fn prompt_number(ctx: Ctx, (message, initial): (String, Option<f64>)) -> Result<Returned<Num>> {
    match ctx.prompts.ask(Question::Number { message, initial }).await? {
        Answer::Number(number) => Ok(Returned(Num(number))),
        other => bail!("unexpected answer {other:?}"),
    }
}

/// Asks for yes or no.
async fn prompt_confirm(ctx: Ctx, (message, initial): (String, Option<bool>)) -> Result<bool> {
    match ctx.prompts.ask(Question::Confirm { message, initial }).await? {
        Answer::Confirm(yes) => Ok(yes),
        other => bail!("unexpected answer {other:?}"),
    }
}
