//! Questions in the terminal of this app.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use mlua::Value;
use requestty::OnEsc;
use requestty::prompt::backend::get_backend;
use requestty::prompt::events::{CrosstermEvents, EventIterator, KeyEvent};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::api::{Api, Ctx};
use crate::variables::to_lua;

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
    api.add("promptSelect", async |ctx: Ctx, (message, choices): (String, Vec<String>)| {
        let selected = ctx.prompts.select(message, &choices).await?;
        Ok(choices[selected].clone())
    })?;
    api.add("promptMultiselect", async |ctx: Ctx, (message, choices): (String, Vec<String>)| {
        match ctx.prompts.ask(Question::Multiselect { message, choices: choices.clone() }).await? {
            Answer::Indexes(all) => Ok(all.iter().filter_map(|i| choices.get(*i).cloned()).collect::<Vec<_>>()),
            other => bail!("unexpected answer {other:?}"),
        }
    })?;
    api.add("promptText", async |ctx: Ctx, (message, initial)| {
        answer(&ctx, Question::Text { message, initial }).await
    })?;
    api.add("promptPassword", async |ctx: Ctx, message| answer(&ctx, Question::Password { message }).await)?;
    api.add("promptNumber", async |ctx: Ctx, (message, initial)| {
        answer(&ctx, Question::Number { message, initial }).await
    })?;
    api.add("promptConfirm", async |ctx: Ctx, (message, initial)| {
        answer(&ctx, Question::Confirm { message, initial }).await
    })
}

async fn answer(ctx: &Rc<crate::engine::Engine>, question: Question) -> Result<Value> {
    let lua = &ctx.lua;
    Ok(match ctx.prompts.ask(question).await? {
        Answer::Text(text) => to_lua(lua, &text)?,
        Answer::Number(number) => to_lua(lua, &client::Num(number))?,
        Answer::Confirm(yes) => Value::Boolean(yes),
        other => bail!("unexpected answer {other:?}"),
    })
}
