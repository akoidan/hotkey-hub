//! Asks a few questions and writes the first config.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use client::color::green;
use client::{ClientService, HttpAgent, HttpClient};
use tracing::{info, warn};

use crate::engine::ping;
use crate::keys::{Hotkey, is_key};
use crate::pairing::pair;
use crate::prompt::{Answer, PromptService, Question};
use crate::settings::HubConfig;

/// For autocompletion in editors.
const TYPES: &str = "hotkey-hub.d.lua";
const HOLD_CHOICES: [&str; 4] = ["Alt", "Ctrl", "Shift", if cfg!(target_os = "macos") { "Cmd" } else { "Win" }];
const ACTIONS: [&str; 5] = ["Left click", "Right click", "Press a key", "Type text", "Start a program"];
#[rustfmt::skip]
const LUA_WORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];

struct NewPc {
    name: String,
    address: String,
}

struct NewShortcut {
    keys: String,
    hotkey: Hotkey,
    name: String,
    command: String,
}

/// Writes nothing if the user cancels a question.
pub async fn create_config(prompts: &PromptService, agent: &HttpAgent, path: &Path, types: &str) -> Result<()> {
    info!("There is no {} yet. Answer a few questions to create it, Esc cancels", green(path.display()));
    let (mut pcs, mut shortcuts) = (Vec::new(), Vec::new());
    loop {
        let pc = choose_pc(prompts, agent, &mut pcs).await?;
        let shortcut = new_shortcut(prompts, &pc, &shortcuts).await?;
        shortcuts.push(shortcut);
        if !confirm(prompts, "Add another shortcut?").await? {
            break;
        }
    }
    let dir = path.parent().context("The config has no folder")?;
    fs::create_dir_all(dir).with_context(|| format!("Unable to create {}", dir.display()))?;
    // never replaces a file
    let file = fs::File::create_new(path).and_then(|mut file| file.write_all(render(&pcs, &shortcuts).as_bytes()));
    file.with_context(|| format!("Unable to write {}", path.display()))?;
    let types_path = dir.join(TYPES);
    fs::write(&types_path, types).with_context(|| format!("Unable to write {}", types_path.display()))?;
    info!("Created {}. Change it in any text editor", green(path.display()));
    Ok(())
}

/// After an update of the app. People who don't have the file don't get it.
pub fn update_types(config: &Path, types: &str) {
    let path = config.with_file_name(TYPES);
    if fs::read_to_string(&path).is_ok_and(|old| old != types)
        && let Err(e) = fs::write(&path, types)
    {
        warn!("Unable to update {}: {e}", path.display());
    }
}

/// Returns its name.
async fn choose_pc(prompts: &PromptService, agent: &HttpAgent, pcs: &mut Vec<NewPc>) -> Result<String> {
    let paired: Vec<_> = agent.paired_ids()?.into_iter().filter(|id| pcs.iter().all(|pc| pc.address != *id)).collect();
    let mut choices: Vec<_> = pcs.iter().map(|pc| format!("{} ({})", pc.name, pc.address)).collect();
    choices.extend(paired.iter().map(|id| format!("{id} (paired)")));
    let mut selected = 0;
    if !choices.is_empty() {
        choices.push("Another PC".to_owned());
        selected = prompts.select("Which PC to control?".to_owned(), &choices).await?;
    }
    if let Some(pc) = pcs.get(selected) {
        return Ok(pc.name.clone());
    }
    let address = match paired.get(selected - pcs.len()) {
        Some(id) => id.clone(),
        None => new_pc(prompts, agent).await?,
    };
    let unused = (1..).map(|i| format!("pc{i}")).find(|name| pcs.iter().all(|pc| pc.name != *name));
    let name = text(prompts, "Name for this PC in the config:", unused, |name| {
        if pcs.iter().any(|pc| pc.name == name) {
            bail!("{name} is already used");
        }
        Ok(name.to_owned())
    })
    .await?;
    pcs.push(NewPc { name: name.clone(), address });
    Ok(name)
}

/// Asks until there is a PC that answers, and pairs with it.
async fn new_pc(prompts: &PromptService, agent: &HttpAgent) -> Result<String> {
    let HubConfig { http, http_request_init: timeout, .. } = HubConfig::default();
    let port = http.client_port;
    let client = ClientService::new(HttpClient::new(agent.clone(), http));
    loop {
        let question = "ID of the PC, it's in the window title of http-remote-pc-control. Or its IP address:";
        let address = text(prompts, question, None, client::normalize_address).await?;
        let connect = async {
            if agent.needs_pairing(&address, port, timeout).await? {
                pair(agent, prompts, &address, port).await?;
            }
            ping(&client, &address, timeout).await
        };
        match connect.await {
            Ok(()) => return Ok(address),
            Err(e) => warn!("Unable to use {address}. An ID looks like K7QM-2XRD. {e:#}"),
        }
    }
}

async fn new_shortcut(prompts: &PromptService, pc: &str, others: &[NewShortcut]) -> Result<NewShortcut> {
    let (keys, hotkey) = loop {
        let message = "Which keys to hold?".to_owned();
        let choices = HOLD_CHOICES.map(str::to_owned).to_vec();
        let Answer::Indexes(held) = prompts.ask(Question::Multiselect { message, choices }).await? else {
            bail!("unexpected answer");
        };
        if held.is_empty() || held.len() > 3 {
            warn!("Select 1 to 3 keys with Space");
            continue;
        }
        let held = held.iter().filter_map(|i| HOLD_CHOICES.get(*i).copied()).collect::<Vec<_>>().join("+");
        let message = format!("Which key to press with {held}? For example 1, a, f5 or space:");
        let key = text(prompts, &message, None, known_key).await?;
        let is_short = key.len() == 1 || key[1..].parse::<u8>().is_ok();
        let keys = format!("{held}+{}", if is_short { key.to_uppercase() } else { key });
        let hotkey = Hotkey::parse(&keys)?;
        match others.iter().find(|other| other.hotkey == hotkey) {
            Some(other) => warn!("{keys} is already used by \"{}\"", other.name),
            None => break (keys, hotkey),
        }
    };
    let action = prompts.select(format!("What should {keys} do on {pc}?"), &ACTIONS.map(str::to_owned)).await?;
    let pc = quote(pc);
    let (name, command) = match action {
        0 => (ACTIONS[0].to_owned(), format!("mouseClick({pc})")),
        1 => (ACTIONS[1].to_owned(), format!("mouseClick({pc}, {{button = \"RIGHT\"}})")),
        2 => {
            let key = text(prompts, "Which key? For example enter, f1 or ctrl+c:", None, key_to_press).await?;
            let command = match Hotkey::parse(&key) {
                Ok(Hotkey { modifiers, key }) => {
                    let held = modifiers.iter().map(|key| quote(key)).collect::<Vec<_>>().join(", ");
                    format!("keyPress({pc}, {}, {{holdKeys = {{{held}}}}})", quote(&key))
                }
                Err(_) => format!("keyPress({pc}, {})", quote(&key)),
            };
            (format!("Press {key}"), command)
        }
        3 => {
            let typed = text(prompts, "Which text?", None, |text| Ok(text.to_owned())).await?;
            (ACTIONS[3].to_owned(), format!("typeText({pc}, {})", quote(&typed)))
        }
        _ => {
            let question = "Full path of the program on that PC:";
            let path = text(prompts, question, None, |path| Ok(path.trim().trim_matches('"').to_owned())).await?;
            (
                format!("Start {}", path.rsplit(['/', '\\']).next().unwrap_or(&path)),
                format!("launchExe({pc}, {})", quote(&path)),
            )
        }
    };
    Ok(NewShortcut { keys, hotkey, name, command })
}

fn known_key(text: &str) -> Result<String> {
    let key = text.trim().to_lowercase();
    if !is_key(&key) || crate::keys::MODIFIERS.contains(&key.as_str()) {
        bail!("There is no key \"{key}\"");
    }
    Ok(key)
}

fn key_to_press(text: &str) -> Result<String> {
    let keys = text.trim().to_lowercase();
    if is_key(&keys) {
        return Ok(keys);
    }
    Hotkey::parse(&keys).map(|_| keys.clone()).with_context(|| format!("There is no key \"{keys}\""))
}

/// Asks again until the answer is right.
async fn text(
    prompts: &PromptService,
    message: &str,
    initial: Option<String>,
    check: impl Fn(&str) -> Result<String>,
) -> Result<String> {
    loop {
        let question = Question::Text { message: message.to_owned(), initial: initial.clone() };
        let Answer::Text(answer) = prompts.ask(question).await? else { bail!("unexpected answer") };
        if answer.trim().is_empty() {
            continue;
        }
        match check(&answer) {
            Ok(answer) => return Ok(answer),
            Err(e) => warn!("{e}"),
        }
    }
}

async fn confirm(prompts: &PromptService, message: &str) -> Result<bool> {
    let question = Question::Confirm { message: message.to_owned(), initial: Some(false) };
    Ok(matches!(prompts.ask(question).await?, Answer::Confirm(true)))
}

fn render(pcs: &[NewPc], shortcuts: &[NewShortcut]) -> String {
    let mut lua = "-- All functions: https://akoidan.github.io/hotkey-hub\nconfig{\n  ips = {\n".to_owned();
    for NewPc { name, address } in pcs {
        let _ = writeln!(lua, "    {} = {},", table_key(name), quote(address));
    }
    lua += "  },\n}\n";
    for NewShortcut { keys, name, command, .. } in shortcuts {
        let _ = write!(lua, "\nshortcut({}, {}, function()\n  {command}\nend)\n", quote(keys), quote(name));
    }
    lua
}

fn table_key(name: &str) -> String {
    let is_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && !LUA_WORDS.contains(&name);
    if is_name { name.to_owned() } else { format!("[{}]", quote(name)) }
}

fn quote(text: &str) -> String {
    let mut quoted = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            // always 3 digits, the next character can be a digit too
            c if c.is_ascii_control() => {
                let _ = write!(quoted, "\\{:03}", u32::from(c));
            }
            c => quoted.push(c),
        }
    }
    quoted + "\""
}
