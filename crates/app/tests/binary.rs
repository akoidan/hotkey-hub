//! Starts the real program with its own config, certificates and fake PCs.
//! On Linux it needs an X server: `xvfb-run cargo test`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use fake_pc::Requests;
use tempfile::TempDir;

struct App {
    child: Child,
    log: PathBuf,
}

impl App {
    fn log(&self) -> String {
        fs::read_to_string(&self.log).unwrap()
    }

    async fn wait_for(&self, text: &str) {
        until(|| self.log().contains(text), || format!("no \"{text}\" in the log:\n{}", self.log())).await;
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn until(done: impl Fn() -> bool, problem: impl Fn() -> String) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "{}", problem());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn command(dir: &Path, config: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hotkey-hub"));
    command.arg("--config-dir").arg(dir).arg("--config-file").arg(dir.join(config));
    command.stdin(Stdio::null());
    command
}

fn start(dir: &Path, config: &str) -> App {
    let log = dir.join("log.txt");
    let file = fs::File::create(&log).unwrap();
    let child = command(dir, config).stdout(file.try_clone().unwrap()).stderr(file).spawn().unwrap();
    App { child, log }
}

async fn setup(shortcut: &str) -> (TempDir, Requests) {
    let dir = TempDir::new().unwrap();
    fake_pc::pair(dir.path()).unwrap();
    let requests = Requests::default();
    let pc = fake_pc::start("msi", "3.0.0", dir.path(), requests.clone()).await.unwrap();
    for name in ["one", "two"] {
        let config = format!(
            "config{{name = '{name}', ips = {{msi = '127.0.0.1:{pc}'}}}}\n\
             shortcut('{shortcut}', 'test', function() keyPress('msi', 'a') end)\n"
        );
        fs::write(dir.path().join(format!("{name}.lua")), config).unwrap();
    }
    fs::write(dir.path().join("broken.lua"), "config{ips = {msi = '127.0.0.1:1'}}\nkeyPres('msi', 'a')\n").unwrap();
    (dir, requests)
}

#[tokio::test(flavor = "multi_thread")]
async fn starts_with_a_new_key_and_asks_to_pair() {
    let (dir, _) = setup("Ctrl+Alt+Shift+F11").await;
    let app = start(dir.path(), "one.lua");
    app.wait_for("App has successfully started").await;
    assert!(app.log().contains("The fingerprint of this PC is "), "{}", app.log());
    assert_eq!(app.log().matches("There is no variables file").count(), 1, "{}", app.log());
    drop(app);

    let new = TempDir::new().unwrap();
    fs::copy(dir.path().join("one.lua"), new.path().join("one.lua")).unwrap();
    let output = command(new.path(), "one.lua").output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success() && text.contains("isn't paired"), "{text}");
    assert!(new.path().join("private.key").exists());
    // an unknown ID needs a terminal, and no command runs before it's paired
    fs::write(new.path().join("id.lua"), "config{ips = {home = 'ABCD-EFGH'}}\nkeyPress('home', 'a')").unwrap();
    let output = command(new.path(), "id.lua").output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success() && text.contains("id.lua:1: config: ABCD-EFGH isn't paired"), "{text}");
    let output = command(new.path(), "one.lua").args(["--pair", "K7QM-2XRD"]).output().unwrap();
    assert!(!output.status.success(), "{output:?}");
    // a fingerprint instead of an ID
    let output = command(new.path(), "one.lua").args(["--pair", "9fta-m4xc-7kqd"]).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success() && text.contains("9FTA-M4XC-7KQD is a fingerprint"), "{text}");
    fs::write(new.path().join("id.lua"), "config{ips = {home = '9FTA-M4XC-7KQD'}}").unwrap();
    let output = command(new.path(), "id.lua").output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success() && text.contains("9FTA-M4XC-7KQD is a fingerprint"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn explains_what_is_wrong_with_the_config() {
    let (dir, _) = setup("Ctrl+Alt+Shift+F10").await;
    let mut app = start(dir.path(), "broken.lua");
    app.wait_for("broken.lua:2").await;
    assert!(app.child.wait_timeout(Duration::from_secs(5)), "still running without a terminal");
    assert!(!app.log().contains("successfully started"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_runs_once_and_exits() {
    let dir = TempDir::new().unwrap();
    fake_pc::pair(dir.path()).unwrap();
    let requests = Requests::default();
    let pc = fake_pc::start("msi", "3.0.0", dir.path(), requests.clone()).await.unwrap();
    let script = |name: &str, key: &str| {
        fs::write(dir.path().join(name), format!("keyPress('127.0.0.1:{pc}', '{key}')")).unwrap();
        command(dir.path(), name).output().unwrap()
    };
    let output = script("one.lua", "a");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(requests.lock().unwrap().len(), 1);
    assert_eq!(script("fails.lua", "f13").status.code(), Some(1));
}

trait WaitTimeout {
    fn wait_timeout(&mut self, time: Duration) -> bool;
}

impl WaitTimeout for Child {
    fn wait_timeout(&mut self, time: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < time {
            if self.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
}

#[cfg(windows)]
const HOTKEY: &str = "Ctrl+F23";
#[cfg(target_os = "linux")]
const HOTKEY: &str = "Ctrl+F11";
#[cfg(target_os = "macos")]
const HOTKEY: &str = "Ctrl+F19";

#[cfg(windows)]
fn press_hotkey() {
    let script = "$k = Add-Type -Name K -PassThru -MemberDefinition '[DllImport(\"user32.dll\")] public static extern \
                  void keybd_event(byte k, byte s, uint f, UIntPtr e);'; \
                  $z = [UIntPtr]::Zero; $k::keybd_event(0x11, 0, 0, $z); $k::keybd_event(0x86, 0, 0, $z); \
                  $k::keybd_event(0x86, 0, 2, $z); $k::keybd_event(0x11, 0, 2, $z)";
    let status = Command::new("powershell").args(["-NoProfile", "-Command", script]).status();
    assert!(status.unwrap().success());
}

#[cfg(target_os = "linux")]
fn press_hotkey() {
    assert!(Command::new("xdotool").args(["key", "ctrl+F11"]).status().unwrap().success());
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn press_hotkey() {
    use std::ffi::c_void;
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
        fn CFRelease(object: *const c_void);
    }
    const CONTROL_KEY: u16 = 0x3b;
    const F19: u16 = 0x50;
    // macOS only recognizes F-keys with the flag of the Fn key
    const FN: u64 = 1 << 23;
    const CONTROL: u64 = 1 << 18;
    assert!(unsafe { AXIsProcessTrusted() } != 0, "the terminal has no Accessibility permission");
    for (key, down, flags) in
        [(CONTROL_KEY, true, CONTROL), (F19, true, CONTROL | FN), (F19, false, CONTROL | FN), (CONTROL_KEY, false, 0)]
    {
        // SAFETY: the event is valid until it's released
        unsafe {
            let event = CGEventCreateKeyboardEvent(std::ptr::null(), key, down);
            CGEventSetFlags(event, flags);
            CGEventPost(0, event);
            CFRelease(event);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Presses Ctrl+F23 (Ctrl+F11 on Linux, keyboards there end with F12, and Ctrl+F19 on macOS) for real, so it's only run by hand: `cargo test -p hotkey-hub -- --ignored`.
/// Linux needs `xdotool`, on macOS the terminal needs the Accessibility permission.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "presses a key on this PC"]
async fn real_key_press_reaches_the_other_pc() {
    let (dir, requests) = setup(HOTKEY).await;
    let app = start(dir.path(), "one.lua");
    app.wait_for("App has successfully started").await;
    press_hotkey();
    until(
        || requests.lock().unwrap().iter().any(|r| r.url == "/keyboard/key-press"),
        || format!("no key press arrived: {:?}\n{}", requests.lock().unwrap(), app.log()),
    )
    .await;
    println!("{}", app.log());
}
