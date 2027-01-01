mod common;

use std::time::{Duration, Instant};

use common::{Test, run, wait};

const ONE: &str = "shortcut('Alt+1', 'x', function() end)";
const TWO: &str = "shortcut('Alt+2', 'x', function() end)";

async fn until(t: &Test, keys: &str) {
    let started = Instant::now();
    while t.script.shortcuts() != [keys] {
        assert!(started.elapsed() < Duration::from_secs(10), "{:?} instead of {keys}", t.script.shortcuts());
        wait(20).await;
    }
}

#[test]
fn a_saved_config_is_loaded() {
    run(async {
        let t = Test::new(ONE).await;
        let script = t.script.clone();
        let watch = tokio::task::spawn_local(async move { script.watch().await });
        wait(100).await;
        t.write("config.lua", &format!("config{{ips = IPS}} {TWO}"));
        until(&t, "Alt+2").await;

        // a mistake changes nothing, and the next save works again
        t.write("config.lua", "config{ips = IPS} shortcut('Alt+3'");
        wait(2000).await;
        assert_eq!(t.script.shortcuts(), ["Alt+2"]);
        t.write("config.lua", "config{ips = IPS} require('helper')");
        t.write("helper.lua", &format!("{ONE} -- helper"));
        until(&t, "Alt+1").await;

        // editors can replace the file, and helpers are watched too
        wait(1200).await;
        let new = t.write("new", TWO);
        std::fs::remove_file(t.dir.path().join("helper.lua")).unwrap();
        wait(1200).await;
        assert_eq!(t.script.shortcuts(), ["Alt+1"]);
        std::fs::rename(new, t.dir.path().join("helper.lua")).unwrap();
        until(&t, "Alt+2").await;
        watch.abort();
    });
}

#[test]
fn can_be_turned_off() {
    run(async {
        let t = Test::empty().await;
        t.write("config.lua", &format!("config{{ips = IPS, autoReload = false}} {ONE}"));
        t.script.reload_shortcuts(None, None).await.unwrap();
        let script = t.script.clone();
        let watch = tokio::task::spawn_local(async move { script.watch().await });
        wait(100).await;
        t.write("config.lua", &format!("config{{ips = IPS}} {TWO}"));
        wait(2000).await;
        assert_eq!(t.script.shortcuts(), ["Alt+1"]);
        watch.abort();
    });
}
