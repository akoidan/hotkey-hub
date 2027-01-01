mod carbon;
mod key_names;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use tracing::error;

use carbon::*;
use key_names::{key_code, modifier_mask};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
/// Marks events and hotkeys of this app.
const OWN: u32 = u32::from_be_bytes(*b"hhub");

enum Command {
    Register { id: u32, modifiers: u32, key: u32 },
    Unregister { id: u32 },
    Quit,
}

type Request = (Command, Sender<Result<()>>);

/// Events of a thread. Carbon allows to post them from other threads.
#[derive(Clone, Copy)]
struct Queue(EventQueueRef);

// SAFETY: it's only used in `PostEventToQueue`, which is thread safe
unsafe impl Send for Queue {}

/// macOS delivers hotkeys to the thread that waits for events. It also registers them, as on Windows:
/// requests go through a channel and an event wakes it up.
pub struct Hotkeys {
    queue: Queue,
    requests: Sender<Request>,
    thread: Option<JoinHandle<()>>,
    registered: BTreeSet<u32>,
    next_id: u32,
}

impl Hotkeys {
    /// `on_press` runs on the hotkey thread.
    pub fn new(on_press: impl Fn(u32) + Send + 'static) -> Result<Self> {
        let (requests, inbox) = channel();
        let (ready, started) = channel();
        let thread = std::thread::Builder::new().name("hotkeys".to_owned()).spawn(move || {
            let _ = ready.send(Queue(unsafe { GetCurrentEventQueue() }));
            listen(&inbox, &on_press);
        })?;
        let queue = started.recv().context("Failed to start the hotkey thread")?;
        Ok(Self { queue, requests, thread: Some(thread), registered: BTreeSet::new(), next_id: 1 })
    }

    pub fn register_hotkey(&mut self, key: &str, modifiers: &[String]) -> Result<u32> {
        let key = key_code(key).with_context(|| format!("Key \"{key}\" can't be used in a hotkey on macOS"))?;
        let modifiers = modifiers.iter().try_fold(0, |all, name| {
            Ok::<_, anyhow::Error>(all | modifier_mask(name).with_context(|| format!("Unknown modifier \"{name}\""))?)
        })?;
        let id = self.next_id;
        self.request(Command::Register { id, modifiers, key })?;
        self.next_id += 1;
        self.registered.insert(id);
        Ok(id)
    }

    pub fn unregister_hotkey(&mut self, id: u32) -> Result<()> {
        if !self.registered.remove(&id) {
            bail!("Hotkey {id} not found");
        }
        self.request(Command::Unregister { id })
    }

    pub fn cleanup_hotkeys(&mut self) {
        for id in std::mem::take(&mut self.registered) {
            if let Err(e) = self.request(Command::Unregister { id }) {
                error!("{e:#}");
            }
        }
    }

    fn request(&self, command: Command) -> Result<()> {
        let (reply, answer) = channel();
        self.requests.send((command, reply)).map_err(|_| anyhow!("The hotkey thread has stopped"))?;
        post(self.queue, &Event::new(OWN, 0)?)?;
        answer.recv_timeout(ANSWER_TIMEOUT).context("The hotkey thread doesn't answer")?
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.cleanup_hotkeys();
        let stopped = self.request(Command::Quit);
        if let (Ok(()), Some(thread)) = (stopped, self.thread.take()) {
            let _ = thread.join();
        }
    }
}

/// Releases itself.
struct Event(EventRef);

impl Event {
    fn new(class: u32, kind: u32) -> Result<Self> {
        let mut event = null_mut();
        check("CreateEvent", unsafe { CreateEvent(null(), class, kind, 0.0, 0, &raw mut event) })?;
        Ok(Self(event))
    }

    /// Blocks until there is one.
    fn next() -> Result<Self> {
        let mut event = null_mut();
        check("ReceiveNextEvent", unsafe { ReceiveNextEvent(0, null(), FOREVER, 1, &raw mut event) })?;
        Ok(Self(event))
    }

    /// Nothing if it's another event.
    fn hotkey(&self) -> Option<u32> {
        let mut hotkey = EventHotKeyID::default();
        // SAFETY: the size is the one of `hotkey`
        let status = unsafe {
            if (GetEventClass(self.0), GetEventKind(self.0)) != (CLASS_KEYBOARD, HOTKEY_PRESSED) {
                return None;
            }
            let data = (&raw mut hotkey).cast();
            let size = size_of::<EventHotKeyID>();
            GetEventParameter(self.0, PARAM_DIRECT_OBJECT, TYPE_HOTKEY_ID, null_mut(), size, null_mut(), data)
        };
        (status == NO_ERROR && hotkey.signature == OWN).then_some(hotkey.id)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { ReleaseEvent(self.0) };
    }
}

fn check(function: &str, status: OSStatus) -> Result<()> {
    ensure!(status == NO_ERROR, "{function} failed: {status}");
    Ok(())
}

fn post(queue: Queue, event: &Event) -> Result<()> {
    check("PostEventToQueue", unsafe { PostEventToQueue(queue.0, event.0, PRIORITY_STANDARD) })
}

fn listen(inbox: &Receiver<Request>, on_press: &impl Fn(u32)) {
    let mut registered = BTreeMap::new();
    loop {
        let event = match Event::next() {
            Ok(event) => event,
            Err(e) => return error!("Hotkeys don't work any more: {e:#}"),
        };
        if let Some(id) = event.hotkey() {
            on_press(id);
            continue;
        }
        for (command, reply) in inbox.try_iter() {
            let quit = matches!(command, Command::Quit);
            let _ = reply.send(execute(&command, &mut registered));
            if quit {
                return;
            }
        }
    }
}

fn execute(command: &Command, registered: &mut BTreeMap<u32, EventHotKeyRef>) -> Result<()> {
    match *command {
        Command::Register { id, modifiers, key } => {
            let mut hotkey = null_mut();
            let own = EventHotKeyID { signature: OWN, id };
            let status =
                unsafe { RegisterEventHotKey(key, modifiers, own, GetEventDispatcherTarget(), 0, &raw mut hotkey) };
            ensure!(status != HOTKEY_EXISTS, "the hotkey is already used by another application");
            check("RegisterEventHotKey", status)?;
            registered.insert(id, hotkey);
        }
        Command::Unregister { id } => {
            let hotkey = registered.remove(&id).with_context(|| format!("Hotkey {id} not found"))?;
            check("UnregisterEventHotKey", unsafe { UnregisterEventHotKey(hotkey) })?;
        }
        Command::Quit => {}
    }
    Ok(())
}

/// Terminals understand this escape sequence.
pub fn set_window_title(title: &str) {
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    let mut out = std::io::stdout();
    if std::io::IsTerminal::is_terminal(&out) {
        let _ = write!(out, "\x1b]0;{title}\x07").and_then(|()| out.flush());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The press is simulated by an event, not by a key.
    #[test]
    fn registers_reports_and_unregisters() {
        let (pressed, presses) = channel();
        let mut hotkeys = Hotkeys::new(move |id| pressed.send(id).unwrap()).unwrap();
        let modifiers = ["control", "alt", "shift"].map(str::to_owned);
        let id = hotkeys.register_hotkey("f20", &modifiers).unwrap();
        let taken = hotkeys.register_hotkey("f20", &modifiers).unwrap_err();
        assert!(taken.to_string().contains("already used"), "{taken:#}");

        let event = Event::new(CLASS_KEYBOARD, HOTKEY_PRESSED).unwrap();
        let own = EventHotKeyID { signature: OWN, id };
        let (size, data) = (size_of::<EventHotKeyID>(), (&raw const own).cast());
        let status = unsafe { SetEventParameter(event.0, PARAM_DIRECT_OBJECT, TYPE_HOTKEY_ID, size, data) };
        assert_eq!(status, NO_ERROR);
        post(hotkeys.queue, &event).unwrap();
        assert_eq!(presses.recv_timeout(ANSWER_TIMEOUT).unwrap(), id);

        hotkeys.unregister_hotkey(id).unwrap();
        assert!(hotkeys.unregister_hotkey(id).is_err());
        hotkeys.register_hotkey("f20", &modifiers).unwrap();
        drop(hotkeys); // stops the thread and frees the hotkey
        let mut again = Hotkeys::new(|_| ()).unwrap();
        again.register_hotkey("f20", &modifiers).unwrap();
        assert!(again.register_hotkey("f24", &modifiers).is_err());
        assert!(again.register_hotkey("a", &["fn".to_owned()]).is_err());
    }

    #[test]
    fn every_key_has_its_own_code() {
        let letters = ('a'..='z').chain('0'..='9').map(String::from);
        let names = letters.chain((1..=20).map(|n| format!("f{n}"))).chain((0..=9).map(|n| format!("numpad_{n}")));
        let codes: Vec<_> = names.map(|name| key_code(&name).unwrap()).collect();
        assert_eq!(codes.iter().collect::<BTreeSet<_>>().len(), codes.len());
    }
}
