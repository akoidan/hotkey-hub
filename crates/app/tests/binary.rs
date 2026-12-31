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

fn command(dir: &Path, port: u16, config: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hotkey-hub"));
    command.arg("--cert-dir").arg(dir).arg("--config-file").arg(dir.join(config));
    command.arg("--variables-file").arg(dir.join("variables.json"));
    command.arg("--api-port").arg(port.to_string());
    command.stdin(Stdio::null());
    command
}

fn start(dir: &Path, port: u16, config: &str) -> App {
    let log = dir.join("log.txt");
    let file = fs::File::create(&log).unwrap();
    let child =
        command(dir, port, config).arg("--api-server").stdout(file.try_clone().unwrap()).stderr(file).spawn().unwrap();
    App { child, log }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

async fn setup(shortcut: &str) -> (TempDir, Requests) {
    let dir = TempDir::new().unwrap();
    fake_pc::create_certificates(dir.path()).unwrap();
    let requests = Requests::default();
    let pc = fake_pc::start("msi", "3.0.0", dir.path(), requests.clone()).await.unwrap();
    for name in ["one", "two"] {
        let config = format!(
            "config{{name = '{name}', ips = {{msi = '127.0.0.1:{pc}'}}}}\n\
             shortcut('{shortcut}', 'test', function() keyPress('msi', 'a') end)\n"
        );
        fs::write(dir.path().join(format!("{name}.lua")), config).unwrap();
    }
    fs::write(dir.path().join("broken.lua"), "config{ips = {msi = '127.0.0.1'}}\nkeyPres('msi', 'a')\n").unwrap();
    (dir, requests)
}

#[tokio::test(flavor = "multi_thread")]
async fn second_start_reloads_the_first_one() {
    let (dir, _) = setup("Ctrl+Alt+Shift+F11").await;
    let port = free_port();
    let app = start(dir.path(), port, "one.lua");
    app.wait_for("App has successfully started").await;

    let second = command(dir.path(), port, "two.lua").output().unwrap();
    assert!(second.status.success(), "{second:?}");
    app.wait_for("two").await;

    let broken = command(dir.path(), port, "broken.lua").output().unwrap();
    assert!(!broken.status.success());
    let text = String::from_utf8_lossy(&broken.stdout) + String::from_utf8_lossy(&broken.stderr);
    assert!(text.contains("broken.lua:2"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn explains_what_is_wrong_with_the_config() {
    let (dir, _) = setup("Ctrl+Alt+Shift+F10").await;
    let mut app = start(dir.path(), free_port(), "broken.lua");
    app.wait_for("broken.lua:2").await;
    assert!(app.child.wait_timeout(Duration::from_secs(5)), "still running without a terminal");
    assert!(!app.log().contains("successfully started"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_runs_once_and_exits() {
    let dir = TempDir::new().unwrap();
    fake_pc::create_certificates(dir.path()).unwrap();
    let requests = Requests::default();
    let pc = fake_pc::start("msi", "3.0.0", dir.path(), requests.clone()).await.unwrap();
    let script = |name: &str, key: &str| {
        fs::write(dir.path().join(name), format!("keyPress('127.0.0.1:{pc}', '{key}')")).unwrap();
        command(dir.path(), free_port(), name).output().unwrap()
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

/// Presses Ctrl+F23 (Ctrl+F11 on Linux, keyboards there end with F12) for real, so it's only run by hand: `cargo test -p hotkey-hub -- --ignored`.
/// Linux needs `xdotool`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "presses a key on this PC"]
async fn real_key_press_reaches_the_other_pc() {
    let (dir, requests) = setup(if cfg!(windows) { "Ctrl+F23" } else { "Ctrl+F11" }).await;
    let app = start(dir.path(), free_port(), "one.lua");
    app.wait_for("App has successfully started").await;
    let status = if cfg!(windows) {
        let script = "$k = Add-Type -Name K -PassThru -MemberDefinition '[DllImport(\"user32.dll\")] public static extern \
                      void keybd_event(byte k, byte s, uint f, UIntPtr e);'; \
                      $z = [UIntPtr]::Zero; $k::keybd_event(0x11, 0, 0, $z); $k::keybd_event(0x86, 0, 0, $z); \
                      $k::keybd_event(0x86, 0, 2, $z); $k::keybd_event(0x11, 0, 2, $z)";
        Command::new("powershell").args(["-NoProfile", "-Command", script]).status()
    } else {
        Command::new("xdotool").args(["key", "ctrl+F11"]).status()
    };
    assert!(status.unwrap().success());
    until(
        || requests.lock().unwrap().iter().any(|r| r.url == "/keyboard/key-press"),
        || format!("no key press arrived: {:?}\n{}", requests.lock().unwrap(), app.log()),
    )
    .await;
    println!("{}", app.log());
}
