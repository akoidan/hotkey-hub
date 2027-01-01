//! What commands send and return, what a config may contain, saved variables and switching configs.

mod common;

use std::collections::BTreeSet;

use common::{Test, run};
use script::Answer;
use serde_json::{Value, json};

#[test]
fn every_documented_function_exists_and_nothing_else() {
    run(async {
        let t = Test::new(
            "local standard = {}
            for name in ('assert collectgarbage coroutine debug dofile error getmetatable io ipairs load loadfile math next os ' ..
              'package pairs pcall rawequal rawget rawlen rawset require select setmetatable string table tonumber tostring ' ..
              'type utf8 warn xpcall _G _VERSION IPS OLD configPath'):gmatch('%S+') do standard[name] = true end
            local ours = {}
            for name in pairs(_G) do if not standard[name] then ours[#ours + 1] = name end end
            persistVariable('ours', ours)",
        )
        .await;
        let ours: BTreeSet<String> = serde_json::from_value(t.variables()["ours"].clone()).unwrap();
        let types = api_docs::generate().unwrap().lua_types;
        let mut documented: BTreeSet<String> = types
            .lines()
            .filter_map(|line| line.strip_prefix("function ")?.split_once('(').map(|(name, _)| name.to_owned()))
            .collect();
        documented.extend(["platform", "print"].map(str::to_owned));
        assert_eq!(ours, documented);
    });
}

#[test]
fn remote_commands_with_all_documented_options() {
    run(async {
        let cases = [
            ("keyPress('msi', 'a')", "POST /keyboard/key-press", json!({"keys": ["a"], "holdKeys": []})),
            (
                "keyPress('msi', {'a', 'b'}, {holdKeys = 'alt', duration = 100 / 2, durationDeviation = 0})",
                "POST /keyboard/key-press",
                json!({"keys": ["a", "b"], "holdKeys": ["alt"], "duration": 50}),
            ),
            (
                "keyPress('msi', 'a', {holdKeys = {'alt', 'shift'}})",
                "POST /keyboard/key-press",
                json!({"keys": ["a"], "holdKeys": ["alt", "shift"]}),
            ),
            (
                "keyPress('msi', 'a', {holdKeys = {}})",
                "POST /keyboard/key-press",
                json!({"keys": ["a"], "holdKeys": []}),
            ),
            (
                "typeText('msi', 'hi')",
                "POST /keyboard/type-text",
                json!({"text": "hi", "keyDelay": 100, "keyDelayDeviation": 0.1}),
            ),
            (
                "typeText('msi', 'hi', {keyDelay = 5, keyDelayDeviation = 0.5})",
                "POST /keyboard/type-text",
                json!({"text": "hi", "keyDelay": 5, "keyDelayDeviation": 0.5}),
            ),
            ("setKeyboardLayout('msi', 'us')", "POST /keyboard/set-layout", json!({"layout": "us"})),
            ("mouseClick('msi')", "POST /mouse/click", json!({"button": "LEFT"})),
            ("mouseClick('msi', {button = 'RIGHT'})", "POST /mouse/click", json!({"button": "RIGHT"})),
            ("mouseMove('msi', 1, 2)", "POST /mouse/move-human", json!({"x": 1, "y": 2, "pixelsPerIteration": 20})),
            (
                "mouseMove('msi', 1, 2, {pixelsPerIteration = 1, delayBetweenIterations = 2, destinationRandomX = 3, \
                 destinationRandomY = 4, curveIntensity = 5.5, curveIntensityDeviation = 6})",
                "POST /mouse/move-human",
                json!({"x": 1, "y": 2, "pixelsPerIteration": 1, "delayBetweenIterations": 2, "destinationRandomX": 3,
                    "destinationRandomY": 4, "curveIntensity": 5.5, "curveIntensityDeviation": 6}),
            ),
            ("mouseMoveLeftClick('msi', 1, 2)", "POST /mouse/move-left-click", json!({"x": 1, "y": 2})),
            ("focusWindow('msi', 7)", "POST /window/by-wid/7/focus", Value::Null),
            (
                "setWindowBounds('msi', 7, {x = 1, y = 2, width = 3, height = 8 / 2})",
                "PATCH /window/by-wid/7",
                json!({"bounds": {"x": 1, "y": 2, "width": 3, "height": 4}}),
            ),
            (
                "assert(launchExe('msi', 'a.exe') == 77)",
                "POST /process",
                json!({"path": "a.exe", "arguments": [], "waitTillFinish": false, "waitTimeout": 300}),
            ),
            (
                "launchExe('msi', 'a.exe', {arguments = {'x'}, waitTillFinish = true, waitTimeout = 9})",
                "POST /process",
                json!({"path": "a.exe", "arguments": ["x"], "waitTillFinish": true, "waitTimeout": 9}),
            ),
            ("killExeByName('msi', 'L2')", "DELETE /process?name=L2", Value::Null),
            ("killExeByPid('msi', 5)", "DELETE /process/5", Value::Null),
        ];
        let t = Test::new("shortcut('Alt+1', 'x', function() load(code)() end)").await;
        for (code, request, body) in cases {
            t.load(&format!("config{{ips = IPS}} shortcut('Alt+1', 'x', function() {code} end)")).await.unwrap();
            t.take_requests();
            t.run("Alt+1").await.unwrap();
            let sent = t.take_requests();
            assert_eq!(sent.len(), 1, "{code}");
            assert_eq!(
                (format!("{} {}", sent[0].method, sent[0].url).as_str(), &sent[0].body),
                (request, &body),
                "{code}"
            );
        }
    });
}

#[test]
fn info_commands_return_values() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function()
              persistVariable('result', {
                ping = ping('msi'),
                active = getActiveWindow('msi').title,
                window = getWindow('msi', 8).bounds.width,
                nothing = getWindow('msi', 8).path == nil,
                pids = getPidsByName('msi', 'L2'),
                none = #getPidsByName('msi', 'nothing'),
                wids = getWindowsIdByPid('msi', 3),
                many = getWindowsIdByMultiplePids('msi', {1, 2}),
                info = getProcessInfo('msi', 4).memory.privateUsage,
                time = getProcessInfo('msi', 4).times.creationTime,
                monitors = getMonitors('msi'),
                monitor = getMonitorInfo('msi', 1).scale,
              })
            end)
            shortcut('Alt+2', 'x', function() focusProcessWindow('msi', 4) end)
            shortcut('Alt+3', 'x', function() focusProcessWindow('msi', 99) end)",
        )
        .await;
        t.run("Alt+1").await.unwrap();
        assert_eq!(
            t.variables()["result"],
            json!({"ping": true, "active": "L2", "window": 300, "nothing": true, "pids": [11, 12], "none": 0,
                "wids": [30, 31], "many": [[10, 11], [20, 21]], "info": 3, "time": 133_000_000_000_000_000_i64,
                "monitors": [1, 2], "monitor": 1.5})
        );
        t.take_requests();
        t.run("Alt+2").await.unwrap();
        assert_eq!(t.take_requests()[1].url, "/window/by-wid/40/focus");
        assert!(t.error("Alt+3").await.contains("it has no windows"));
    });
}

#[test]
fn wrong_calls_are_explained() {
    run(async {
        let t = Test::empty().await;
        for (code, expected) in [
            ("keyPress('msi', 'a', {holdKey = 'alt'})", "unknown field `holdKey`"),
            ("keyPress('msi', 'aa')", "unknown key \"aa\""),
            ("keyPress('msi', 'a', {holdKeys = {'nope'}})", "unknown key \"nope\""),
            ("keyPress('msi', 'a', {duration = 5})", "at least 50"),
            ("keyPress('msi')", "keyPress"),
            ("keyPress('msi', 'a', 5)", "options should be a table"),
            ("keyPress('nope', 'a')", "unknown PC \"nope\""),
            ("focusWindow('msi', nil)", "focusWindow"),
            ("setWindowBounds('msi', 1, {x = 1, y = 2, width = 3})", "missing field `height`"),
            ("mouseClick('msi', {button = 'left'})", "unknown variant `left`"),
            ("transaction('a', function() end, {prio = 1})", "unknown field `prio`"),
            ("config{ips = {}}", "can't be used inside a shortcut"),
            ("shortcut('Alt+3', 'x', function() end)", "can't be used inside a shortcut"),
            ("persistVariable('delay', 1)", "is the name of a function"),
            ("persistVariable('x', print)", "can't be saved"),
            ("local x = {} x.x = x persistVariable('x', x)", "contains itself"),
        ] {
            t.load(&format!("config{{ips = IPS}}\nshortcut('Alt+1', 'x', function() {code} end)")).await.unwrap();
            t.take_requests();
            let error = t.error("Alt+1").await;
            assert!(error.contains(expected) && error.starts_with("config.lua:2: "), "{code}: {error}");
            assert!(t.take_requests().is_empty(), "{code}");
        }
    });
}

#[test]
fn wrong_configs_are_explained() {
    run(async {
        let t = Test::empty().await;
        for (text, expected) in [
            ("keyPress(IPS.msi, 'a') config{}", "should go before the first command"),
            ("config{ips = IPS} config{ips = IPS}", "only once"),
            ("config{ips = 5}", "invalid type"),
            ("keyPress('127.0.0.1:x', 'a')", "Invalid port"),
            ("keyPress('', 'a')", "unknown PC"),
            ("uploadFile(IPS.msi, {srcBin = data, destPath = 'a'})", "exactly one of"),
            ("config{ips = IPS, port = 1}", "unknown field `port`"),
            ("config{ips = IPS, rgb = {deviceName = 'x', onLed = 'red'}}", "Invalid color"),
            ("config{ips = IPS, rgb = {}}", "missing field `deviceName`"),
            ("config{ips = {pc = '123.123.12:10s'}}", "config: ips.pc: Invalid port \"10s\""),
            ("config{ips = {pc = '123.123.12'}}", "config: ips.pc: Invalid IP address"),
            ("config{ips = {pc = 'K7QM-2XR'}}", "config: ips.pc: \"K7QM-2XR\" isn't an ID"),
            ("config{ips = {pc = '9FTA-M4XC-7KQD'}}", "config: ips.pc: 9FTA-M4XC-7KQD is a fingerprint"),
            ("config{ips = IPS, clientPort = 0}", "clientPort should be"),
            (
                "config{ips = IPS} keyPress('123.123.12:10s', 'a')",
                "keyPress: Can't execute /keyboard/key-press: Invalid port",
            ),
            ("keyPress('123.123.12', 'a')", "Invalid IP address"),
            ("config{ips = IPS} keyPress('9FTA-M4XC-7KQD', 'a')", "is a fingerprint"),
            ("config{ips = {old = OLD}}", "Unsupported client version 2.9.0 on old"),
            ("config{ips = {off = '127.0.0.1:1'}}", "GET:off:FAIL"),
            ("config{ips = IPS} shortcut('1', 'x', function() end)", "needs 1 to 3 modifiers"),
            ("config{ips = IPS} shortcut('Alt+1', 'x')", "shortcut"),
            (
                "config{ips = IPS} shortcut('Alt+1', 'x', function() end, {behaviour = 'stop'})",
                "unknown variant `stop`",
            ),
            (
                "config{ips = IPS} shortcut('Alt+1', 'x', function() end, {groupWith = 'a'})",
                "groupWith needs behaviour",
            ),
            (
                "config{ips = IPS} shortcut('Alt+Shift+1', 'x', function() end) shortcut('shift+alt+1', 'y', function() end)",
                "already used by \"x\"",
            ),
            ("config{ips = IPS} shortcut('Alt+F24', 'x', function() end)", "Unable to register Alt+F24"),
            (
                "config{ips = IPS} keyPress('mssi', 'a')",
                "config.lua:1: keyPress: Can't execute /keyboard/key-press, unknown PC \"mssi\"",
            ),
            ("config{ips = IPS", "config.lua:1:"),
        ] {
            let error = t.load_error(text).await;
            assert!(error.contains(expected), "{text}: {error}");
            assert!(t.host.hotkeys.borrow().is_empty());
        }
    });
}

#[test]
fn variables_survive_a_restart() {
    run(async {
        let config = "shortcut('Alt+1', 'x', function()
              wids = wids or {}
              wids.pp = 5
              persistVariable('wids', wids)
              persistVariable('flag', false)
              persistVariable('gone', 1) persistVariable('gone', nil)
              other = 1
            end)
            shortcut('Alt+2', 'x', function() keyPress('msi', wids.pp == 5 and flag == false and other == nil and 'a' or 'b') end)";
        let t = Test::new(config).await;
        t.run("Alt+1").await.unwrap();
        let saved = t.variables();
        assert_eq!((&saved["wids"], &saved["flag"], saved.get("gone")), (&json!({"pp": 5}), &json!(false), None));
        t.script.reload_shortcuts(None, None).await.unwrap();
        t.run("Alt+2").await.unwrap();
        assert_eq!(t.pressed(), "msi:a");
    });
}

#[test]
fn variables_with_comments_are_an_error() {
    run(async {
        let t = Test::new("shortcut('Alt+1', 'x', function() end)").await;
        std::fs::write(t.dir.path().join("other.json"), "{\"a\": 1, // comment\n}").unwrap();
        let error = t.script.reload_shortcuts(None, Some(t.dir.path().join("other.json"))).await.unwrap_err();
        assert!(format!("{error:#}").contains("not valid JSON"));
    });
}

#[test]
fn a_reload_keeps_hotkeys_and_running_shortcuts() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() delay(500) keyPress('msi', 'a') end)
            shortcut('Shift+Alt+2', 'x', function() end)",
        )
        .await;
        let id = t.script.hotkey_id("Alt+1");
        let running = t.press("Alt+1");
        common::wait(10).await;
        t.load("config{ips = IPS, name = 'new'} shortcut('alt+1', 'x', function() keyPress('msi', 'b') end) shortcut('Alt+3', 'x', function() end)")
            .await
            .unwrap();
        assert_eq!(t.script.hotkey_id("Alt+1"), id);
        let hotkeys: Vec<_> = t.host.hotkeys.borrow().values().cloned().collect();
        assert_eq!(hotkeys, ["alt+1", "alt+3"]);
        assert_eq!(*t.host.title.borrow(), "new");
        t.run("Alt+1").await.unwrap();
        running.await.unwrap().unwrap();
        assert_eq!(t.pressed(), "msi:b msi:a");

        // a broken config changes nothing
        t.load_error(
            "config{ips = IPS} shortcut('Alt+4', 'x', function() end) shortcut('Alt+F24', 'x', function() end)",
        )
        .await;
        assert_eq!(t.host.hotkeys.borrow().len(), 2);
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:b");
    });
}

#[test]
fn switching_configs_from_a_shortcut() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() reloadConfig('second.lua') persistVariable('late', 'yes') keyPress('msi', 'a') end)
            shortcut('Alt+2', 'x', function() promptConfig() end)",
        )
        .await;
        t.write(
            "second.lua",
            "config{ips = IPS} local helper = require('helper')
            shortcut('Alt+1', 'x', function() keyPress('msi', late == 'yes' and helper.key) end)
            shortcut('Alt+2', 'x', function() promptConfig('Which?') end)",
        );
        std::fs::write(t.dir.path().join("helper.lua"), "return {key = 'h'}").unwrap();
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:a");
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:h");
        t.ui.answers.lock().unwrap().push(Answer::Index(0));
        t.run("Alt+2").await.unwrap();
        assert_eq!(*t.ui.asked.lock().unwrap(), ["Which? config.lua,second.lua"]);
        assert_eq!(*t.host.title.borrow(), "test");
    });
}

#[test]
fn prompts() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function()
              persistVariable('answers', {
                promptSelect('?', {'a', 'b'}), promptMultiselect('?', {'a', 'b', 'c'}), promptText('?', 'x'),
                promptPassword('?'), promptNumber('?') + 1, promptConfirm('?')
              })
            end)
            shortcut('Alt+2', 'x', function() promptText('open') end, {behaviour = 'pausable'})
            shortcut('Alt+3', 'x', function() promptSelect('?', {}) end)",
        )
        .await;
        *t.ui.answers.lock().unwrap() = vec![
            Answer::Confirm(true),
            Answer::Number(4.0),
            Answer::Text("pw".into()),
            Answer::Text("t".into()),
            Answer::Indexes(vec![0, 2]),
            Answer::Index(1),
        ];
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.variables()["answers"], json!(["b", ["a", "c"], "t", "pw", 5, true]));
        let open = t.press("Alt+2");
        common::wait(30).await;
        assert!(t.error("Alt+1").await.contains("another prompt is already open"));
        t.run("Alt+2").await.unwrap();
        open.await.unwrap().unwrap();
        assert!(t.error("Alt+3").await.contains("nothing to choose"));
    });
}

#[test]
fn rgb_settings() {
    run(async {
        let t = Test::empty().await;
        t.load("config{ips = IPS, rgb = {deviceName = 'HyperX', onLed = '#010203'}} shortcut('Alt+1', 'x', function() end)").await.unwrap();
        let rgb = t.host.rgb.borrow().clone().unwrap();
        assert_eq!((rgb.on_led, rgb.error_led, rgb.server_port), ([1, 2, 3], [255, 0, 0], 6742));
        assert_eq!((rgb.key_map_fn)("Key: Page Up").unwrap(), "page_up");
        t.load("config{ips = IPS, rgb = {deviceName = 'x', keyMapFn = function(n) return n:sub(6) end}} shortcut('Alt+1', 'x', function() end)")
            .await
            .unwrap();
        let rgb = t.host.rgb.borrow().clone().unwrap();
        assert_eq!((rgb.key_map_fn)("Key: a").unwrap(), "a");
    });
}
