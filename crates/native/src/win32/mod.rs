mod key_names;

use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use tracing::error;
use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, WPARAM};
use windows::Win32::System::Console::SetConsoleTitleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
};
use windows::core::HSTRING;

use key_names::{key_code, modifier_mask};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

enum Command {
    Register { id: i32, modifiers: HOT_KEY_MODIFIERS, key: u32 },
    Unregister { id: i32 },
    Quit,
}

type Request = (Command, Sender<Result<()>>);

/// Windows only delivers a hotkey to the thread that registered it. So the thread that waits for keys
/// also registers them: requests go through a channel and a message wakes it up.
pub struct Hotkeys {
    thread_id: u32,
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
            let mut message = MSG::default();
            unsafe {
                // creates the message queue, before it others can't post here
                let _ = PeekMessageW(&raw mut message, None, 0, 0, PM_NOREMOVE);
                let _ = ready.send(GetCurrentThreadId());
            }
            listen(&inbox, &on_press);
        })?;
        let thread_id = started.recv().context("Failed to start the hotkey thread")?;
        Ok(Self { thread_id, requests, thread: Some(thread), registered: BTreeSet::new(), next_id: 1 })
    }

    pub fn register_hotkey(&mut self, key: &str, modifiers: &[String]) -> Result<u32> {
        let key = key_code(key).with_context(|| format!("Key \"{key}\" can't be used in a hotkey on Windows"))?;
        let modifiers = modifiers.iter().try_fold(HOT_KEY_MODIFIERS(0), |all, name| {
            Ok::<_, anyhow::Error>(all | modifier_mask(name).with_context(|| format!("Unknown modifier \"{name}\""))?)
        })?;
        let id = self.next_id;
        self.request(Command::Register { id: id.cast_signed(), modifiers, key })?;
        self.next_id += 1;
        self.registered.insert(id);
        Ok(id)
    }

    pub fn unregister_hotkey(&mut self, id: u32) -> Result<()> {
        if !self.registered.remove(&id) {
            bail!("Hotkey {id} not found");
        }
        self.request(Command::Unregister { id: id.cast_signed() })
    }

    pub fn cleanup_hotkeys(&mut self) {
        for id in std::mem::take(&mut self.registered) {
            if let Err(e) = self.request(Command::Unregister { id: id.cast_signed() }) {
                error!("{e:#}");
            }
        }
    }

    fn request(&self, command: Command) -> Result<()> {
        let (reply, answer) = channel();
        self.requests.send((command, reply)).map_err(|_| anyhow!("The hotkey thread has stopped"))?;
        unsafe { PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(0)) }?;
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

fn listen(inbox: &Receiver<Request>, on_press: &impl Fn(u32)) {
    let mut message = MSG::default();
    // 0 is WM_QUIT and -1 is an error
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_HOTKEY {
            if let Ok(id) = u32::try_from(message.wParam.0) {
                on_press(id);
            }
            continue;
        }
        for (command, reply) in inbox.try_iter() {
            let quit = matches!(command, Command::Quit);
            let _ = reply.send(execute(&command));
            if quit {
                return;
            }
        }
    }
}

fn execute(command: &Command) -> Result<()> {
    match *command {
        Command::Register { id, modifiers, key } => unsafe { RegisterHotKey(None, id, modifiers, key) }.map_err(|e| {
            if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                anyhow!("the hotkey is already used by another application")
            } else {
                e.into()
            }
        }),
        Command::Unregister { id } => Ok(unsafe { UnregisterHotKey(None, id) }?),
        Command::Quit => Ok(()),
    }
}

pub fn set_window_title(title: &str) {
    if let Err(e) = unsafe { SetConsoleTitleW(&HSTRING::from(title)) } {
        tracing::debug!("Unable to set the window title: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};

    /// Uses F24, which no keyboard has. The press is simulated by a message, not by a key.
    #[test]
    fn registers_reports_and_unregisters() {
        let (pressed, presses) = channel();
        let mut hotkeys = Hotkeys::new(move |id| pressed.send(id).unwrap()).unwrap();
        let modifiers = ["control", "alt", "shift"].map(str::to_owned);
        let id = hotkeys.register_hotkey("f24", &modifiers).unwrap();
        let taken = hotkeys.register_hotkey("f24", &modifiers).unwrap_err();
        assert!(taken.to_string().contains("already used"), "{taken:#}");

        unsafe { PostThreadMessageW(hotkeys.thread_id, WM_HOTKEY, WPARAM(id as usize), LPARAM(0)) }.unwrap();
        assert_eq!(presses.recv_timeout(ANSWER_TIMEOUT).unwrap(), id);

        hotkeys.unregister_hotkey(id).unwrap();
        assert!(hotkeys.unregister_hotkey(id).is_err());
        hotkeys.register_hotkey("f24", &modifiers).unwrap();
        drop(hotkeys); // stops the thread and frees the hotkey
        let mut again = Hotkeys::new(|_| ()).unwrap();
        again.register_hotkey("f24", &modifiers).unwrap();
        assert!(again.register_hotkey("audio_rewind", &modifiers).is_err());
        assert_eq!(modifier_mask("control").unwrap() | MOD_ALT | MOD_SHIFT, MOD_CONTROL | MOD_ALT | MOD_SHIFT);
    }
}
