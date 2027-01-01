mod common;

use common::{Test, run};

fn urls(t: &Test) -> Vec<String> {
    t.take_requests().iter().map(|r| format!("{} {}", r.pc, r.url)).collect()
}

#[test]
fn a_script_needs_no_config_and_no_shortcuts() {
    run(async {
        let t = Test::empty().await;
        t.load("uploadFile(IPS.asus, {srcBin = 'x', destPath = 'a.bin'})").await.unwrap();
        // no pings
        assert_eq!(urls(&t), ["asus /file"]);
        t.load(
            "for _ = 1, 2 do delay(10) keyPress(IPS.msi, 'a') end
            threads(function() keyPress(IPS.msi, 'b') end, function() delay(20) keyPress(IPS.asus, 'c') end)
            transaction('x', function() keyPress(IPS.msi, 'd') end)
            persistVariable('saved', now() > 0)",
        )
        .await
        .unwrap();
        assert_eq!(t.pressed(), "msi:a msi:a msi:b asus:c msi:d");
        assert_eq!(t.variables()["saved"], true);
        assert!(t.script.shortcuts().is_empty() && t.script.config_paths().is_empty());
        t.load("").await.unwrap();
        assert!(t.load_error("delay(1)\nkeyPress(IPS.msi, 'f13')").await.starts_with("config.lua:2: keyPress: POST:"));
    });
}

#[test]
fn addresses_and_names_work_together() {
    run(async {
        let t = Test::empty().await;
        // the port comes from the config if the address has none
        t.load("config{clientPort = tonumber(IPS.msi:match(':(%d+)'))} keyPress('127.0.0.1', 'a') keyPress('localhost', 'b')")
            .await
            .unwrap();
        assert_eq!(t.pressed(), "msi:a msi:b");
        t.load("config{ips = {msi = IPS.msi}} shortcut('Alt+1', 'x', function() keyPress('msi', 'a') keyPress(IPS.asus, 'b') end)")
            .await
            .unwrap();
        // is it paired, and is it the right version
        assert_eq!(urls(&t), ["msi /app/ping"; 2]);
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:a asus:b");
        t.load("shortcut('Alt+2', 'x', function() keyPress(IPS.asus, 'c') end) keyPress(IPS.msi, 'd')").await.unwrap();
        assert_eq!(t.pressed(), "msi:d");
        t.run("Alt+2").await.unwrap();
        assert_eq!(t.pressed(), "asus:c");
    });
}

#[test]
fn a_script_keeps_the_running_config() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() keyPress('msi', 'a') end)
            shortcut('Alt+2', 'x', function() reloadConfig('scripts/one.lua') end)",
        )
        .await;
        std::fs::create_dir(t.dir.path().join("scripts")).unwrap();
        let path = t.write("scripts/one.lua", "uploadFile(IPS.asus, {srcPath = 'near.txt'}) persistVariable('x', 1)");
        std::fs::write(t.dir.path().join("scripts/near.txt"), "1").unwrap();
        let other = t.dir.path().join("other.json");
        t.script.reload_shortcuts(Some(path), Some(other.clone())).await.unwrap();
        t.run("Alt+2").await.unwrap();
        assert_eq!(urls(&t), ["asus /file", "asus /file"]);
        assert_eq!((common::read_json(&other)["x"].clone(), t.variables()["x"].clone()), (1.into(), 1.into()));
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:a");
        assert_eq!(t.script.config_paths().len(), 1);
        // but the config itself can lose its shortcuts
        t.load("").await.unwrap();
        assert!(t.script.shortcuts().is_empty() && t.host.hotkeys.borrow().is_empty());
    });
}

#[test]
fn the_config_can_change_the_log_level() {
    run(async {
        let t = Test::empty().await;
        t.load("config{logLevel = 'debug'} keyPress(IPS.msi, 'a')").await.unwrap();
        assert_eq!(*t.host.log_level.borrow(), Some(script::LogLevel::Debug));
        assert!(t.load_error("config{logLevel = 'all'}").await.contains("unknown variant `all`"));
    });
}
