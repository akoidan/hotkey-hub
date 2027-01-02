//! How shortcuts behave, against fake PCs. Ported from tests/scenarios.spec.ts.

mod common;

use common::{Test, run, wait};
use script::KeyState;

const LOOP: &str = "while true do keyPress('msi', 'a') delay(20) end";

#[test]
fn pausable_second_press_stops_third_starts_again() {
    run(async {
        let t = Test::new(&format!("shortcut('Alt+1', 'x', function() {LOOP} end, {{behaviour = 'pausable'}})")).await;
        let first = t.press("Alt+1");
        wait(100).await;
        assert!(t.pressed().contains("msi:a"));
        t.run("Alt+1").await.unwrap();
        first.await.unwrap().unwrap(); // a pause isn't an error
        t.pressed();
        wait(60).await;
        assert_eq!(t.pressed(), "");
        t.press("Alt+1");
        wait(60).await;
        assert!(t.pressed().contains("msi:a"));
    });
}

/// The riskiest part of the rewrite: nothing in the script may survive or notice a pause.
#[test]
fn pause_cant_be_caught_and_releases_everything() {
    run(async {
        let t = Test::new(
            "local function forever() while true do delay(10) end end
            shortcut('Alt+1', 'x', function()
              try(function()
                pcall(function()
                  threads(
                    function() transaction('a', forever) end,
                    function() transaction('b', function() try(forever, function() keyPress('msi', 'c') end) end) end,
                    function() transaction('a', function() keyPress('msi', 'd') end) end,
                    function() promptText('?') end
                  )
                end)
                keyPress('msi', 'e')
              end, function() keyPress('msi', 'f') end)
              keyPress('msi', 'g')
            end, {behaviour = 'pausable'})
            shortcut('Alt+2', 'y', function()
              transaction('a', function() transaction('b', function() keyPress('msi', '2') end) end)
              promptText('again')
            end)",
        )
        .await;
        let first = t.press("Alt+1");
        wait(80).await;
        assert_eq!(*t.ui.asked.lock().unwrap(), ["?"]);
        t.run("Alt+1").await.unwrap();
        first.await.unwrap().unwrap();
        assert_eq!(t.pressed(), "");
        t.ui.answers.lock().unwrap().push(script::Answer::Text("ok".into()));
        t.run("Alt+2").await.unwrap();
        assert_eq!(t.pressed(), "msi:2");
    });
}

#[test]
fn restart_starts_from_the_beginning() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() keyPress('msi', 'a') delay(100) keyPress('msi', 'b') end, {behaviour = 'restart'})",
        )
        .await;
        let first = t.press("Alt+1");
        wait(50).await;
        t.run("Alt+1").await.unwrap();
        first.await.unwrap().unwrap();
        assert_eq!(t.pressed(), "msi:a msi:a msi:b");
    });
}

#[test]
fn groups() {
    run(async {
        let shortcut = |keys, key, behaviour| {
            format!(
                "shortcut('{keys}', 'x', function() while true do keyPress('msi', '{key}') delay(10) end end, \
                {{behaviour = '{behaviour}', groupWith = '{behaviour}'}})\n"
            )
        };
        let t = Test::new(
            &[
                shortcut("Alt+1", "a", "restart"),
                shortcut("Alt+2", "b", "restart"),
                shortcut("Alt+3", "c", "pausable"),
                shortcut("Alt+4", "d", "pausable"),
            ]
            .concat(),
        )
        .await;
        let first = t.press("Alt+1");
        wait(40).await;
        t.press("Alt+2");
        first.await.unwrap().unwrap();
        t.pressed();
        wait(60).await;
        let keys = t.pressed();
        assert!(keys.contains('b') && !keys.contains('a'), "{keys}");
        t.script.destroy();

        let t = Test::new(&[shortcut("Alt+3", "c", "pausable"), shortcut("Alt+4", "d", "pausable")].concat()).await;
        let third = t.press("Alt+3");
        wait(40).await;
        t.run("Alt+4").await.unwrap(); // only stops the other one
        third.await.unwrap().unwrap();
        t.pressed();
        wait(40).await;
        assert_eq!(t.pressed(), "");
    });
}

#[test]
fn stacking_runs_again() {
    run(async {
        let t = Test::new("shortcut('Alt+1', 'x', function() keyPress('msi', 'a') delay(50) keyPress('msi', 'b') end)")
            .await;
        let (first, second) = (t.press("Alt+1"), t.press("Alt+1"));
        first.await.unwrap().unwrap();
        second.await.unwrap().unwrap();
        assert_eq!(t.pressed(), "msi:a msi:a msi:b msi:b"); // no locks on their own
    });
}

#[test]
fn a_failed_shortcut_starts_again_on_the_next_press() {
    run(async {
        for behaviour in ["pausable", "restart"] {
            let t = Test::new(&format!(
                "n = 0 shortcut('Alt+1', 'x', function()
                  n = n + 1 if n == 1 then keyPress('msi', 'f13') end keyPress('msi', 'b')
                end, {{behaviour = '{behaviour}'}})"
            ))
            .await;
            assert!(t.error("Alt+1").await.contains("broken key"));
            t.run("Alt+1").await.unwrap();
            assert_eq!(t.pressed(), "msi:f13 msi:b");
        }
    });
}

const QUEUE: &str = "
    local function wait(name, key, priority)
      transaction(name, function() keyPress('msi', key) delay(60) keyPress('msi', key) end, {priority = priority})
    end
    for i, args in ipairs{{'a', 0}, {'b', 5}, {'c', 1}, {'d', 1}, {'e', -1}} do
      shortcut('Alt+' .. i, 'x', function() wait('msi', args[1], args[2]) end, {behaviour = 'pausable'})
    end";

#[test]
fn transactions_dont_interleave_and_wait_by_priority() {
    run(async {
        let t = Test::new(QUEUE).await;
        let mut runs = Vec::new();
        for i in 1..=5 {
            runs.push(t.press(&format!("Alt+{i}")));
            wait(5).await;
        }
        for run in runs {
            run.await.unwrap().unwrap();
        }
        assert_eq!(t.pressed().replace("msi:", ""), "a a e e c c d d b b");
    });
}

#[test]
fn a_stopped_waiter_leaves_the_queue() {
    run(async {
        let t = Test::new(QUEUE).await;
        let runs: Vec<_> = (1..=4).map(|i| t.press(&format!("Alt+{i}"))).collect();
        wait(30).await;
        t.run("Alt+3").await.unwrap();
        for run in runs {
            run.await.unwrap().unwrap();
        }
        assert_eq!(t.pressed().replace("msi:", ""), "a a d d b b");
    });
}

#[test]
fn a_failure_releases_the_transaction_and_nesting_doesnt_block() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() transaction('m', function() delay(30) keyPress('msi', 'f13') end) end)
            shortcut('Alt+2', 'x', function()
              transaction('m', function()
                transaction('m', function() keyPress('msi', 'a') end)
                threads(function() transaction('m', function() keyPress('msi', 'b') end) end)
                try(function() shuffle('random', function() transaction('m', function() keyPress('msi', 'c') end) end) end)
                keyPress('msi', 'd') delay(30) keyPress('msi', 'e')
              end)
            end)",
        )
        .await;
        let failing = t.press("Alt+1");
        wait(10).await;
        let (second, third) = (t.press("Alt+2"), t.press("Alt+2"));
        assert!(failing.await.unwrap().is_err());
        second.await.unwrap().unwrap();
        third.await.unwrap().unwrap();
        assert_eq!(t.pressed().replace("msi:", ""), "f13 a b c d e a b c d e");
    });
}

#[test]
fn threads_run_together_and_one_error_stops_all() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function()
              threads(
                function() keyPress('msi', 'a') delay(40) keyPress('msi', 'b') end,
                function() delay(20) keyPress('asus', 'c') end
              )
              keyPress('msi', 'd')
            end)
            shortcut('Alt+2', 'x', function()
              threads(function() while true do keyPress('asus', 'a') delay(5) end end, function() delay(40) error('oops') end)
            end)",
        )
        .await;
        t.run("Alt+1").await.unwrap();
        assert_eq!(t.pressed(), "msi:a asus:c msi:b msi:d");
        assert_eq!(t.error("Alt+2").await, "config.lua:10: oops");
        t.pressed();
        wait(40).await;
        assert_eq!(t.pressed(), "");
    });
}

#[test]
fn try_logs_calls_catch_and_goes_on() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function()
              local ok = try(function() keyPress('msi', 'f13') keyPress('msi', 'a') end)
              if not ok then keyPress('msi', 'b') end
              try(function()
                try(function() error('inner') end, function(e) reason = e end)
                if try(function() end) then keyPress('msi', 'c') end
              end, function() keyPress('msi', 'd') end)
              persistVariable('saved', reason)
              try(function() error('x') end, function() keyPress('msi', 'f13') end)
              keyPress('msi', 'e')
            end)",
        )
        .await;
        let error = t.error("Alt+1").await;
        assert!(error.starts_with("config.lua:10: keyPress: POST:msi:500"), "{error}");
        assert_eq!(t.pressed().replace("msi:", ""), "f13 b c f13");
        assert_eq!(t.variables()["saved"], "config.lua:6: inner");
    });
}

#[test]
fn shuffle() {
    run(async {
        let t = Test::new(
            "local function key(k) return function() keyPress('msi', k) end end
            shortcut('Alt+1', 'x', function() shuffle('reverse', key('a'), key('b'), key('c')) end)
            shortcut('Alt+2', 'x', function() shuffle('random', key('a'), key('b'), key('c')) end)
            shortcut('Alt+3', 'x', function() shuffle('what', key('a')) end)",
        )
        .await;
        for expected in ["c b a", "a b c", "c b a"] {
            t.run("Alt+1").await.unwrap();
            assert_eq!(t.pressed().replace("msi:", ""), expected);
        }
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..30 {
            t.run("Alt+2").await.unwrap();
            let keys = t.pressed().replace("msi:", "");
            let mut sorted: Vec<_> = keys.split(' ').collect();
            sorted.sort_unstable();
            assert_eq!(sorted, ["a", "b", "c"]);
            seen.insert(keys);
        }
        assert!(seen.len() > 1);
        assert!(t.error("Alt+3").await.contains("expected `random` or `reverse`"));
    });
}

#[test]
fn delays() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+1', 'x', function() delay(0) delay(50) end)
            shortcut('Alt+2', 'x', function() delay(50, {deviation = 0.5, hugeDelay = 100, hugeDelayChance = 1}) end)
            shortcut('Alt+3', 'x', function() delay(1, {hugeDelay = 5000, hugeDelayChance = 0}) end)
            shortcut('Alt+4', 'x', function() delay(-1) end)
            shortcut('Alt+5', 'x', function() delay(nil) end)",
        )
        .await;
        // Virtual time: sleeps end at once and take exactly as long as asked, however slow the machine is
        tokio::time::pause();
        let time = async |keys| {
            let start = tokio::time::Instant::now();
            t.run(keys).await.unwrap();
            start.elapsed().as_millis()
        };
        assert!((50..=52).contains(&time("Alt+1").await));
        assert!((125..=177).contains(&time("Alt+2").await));
        assert!(time("Alt+3").await <= 3);
        assert!(t.error("Alt+4").await.contains("can't wait"));
        assert!(t.error("Alt+5").await.starts_with("config.lua:6: delay:"));
    });
}

#[test]
fn an_endless_loop_is_stopped() {
    run(async {
        let t = Test::new("shortcut('Alt+1', 'x', function() while true do end end)").await;
        assert!(t.error("Alt+1").await.contains("stuck in a loop"));
        assert!(t.load_error("while true do end").await.contains("stuck in a loop"));
    });
}

#[test]
fn lights() {
    run(async {
        let t = Test::new(
            "shortcut('Alt+F1', 'x', function() delay(200) end)
            shortcut('Alt+F2', 'x', function() error('x') end)
            shortcut('Alt+F3', 'x', function() while true do delay(5) end end, {behaviour = 'pausable'})",
        )
        .await;
        let colors = || {
            let all = std::mem::take(&mut *t.host.colors.borrow_mut());
            all.into_iter().map(|(key, state)| format!("{key}:{state:?}")).collect::<Vec<_>>().join(" ")
        };
        t.run("Alt+F1").await.unwrap();
        assert_eq!(colors(), "f1:On f1:Off");
        let first = t.press("Alt+F1");
        wait(60).await;
        let second = t.press("Alt+F1");
        first.await.unwrap().unwrap();
        assert_eq!(colors(), "f1:On f1:On"); // the second one still runs
        second.await.unwrap().unwrap();
        assert_eq!(colors(), "f1:Off");
        t.run("Alt+F2").await.unwrap_err();
        assert_eq!(colors(), "f2:On f2:Error");
        let first = t.press("Alt+F3");
        wait(15).await;
        t.run("Alt+F3").await.unwrap();
        first.await.unwrap().unwrap();
        assert!(colors().ends_with("f3:Off"));
        assert_eq!(t.host.colors.borrow().last(), None::<&(String, KeyState)>);
    });
}

#[test]
fn request_ids_show_where_a_command_ran() {
    run(async {
        let t = Test::new(
            "shortcut('Ctrl+Alt+F9', 'x', function()
              threads(function() transaction('msi', function() keyPress('msi', 'a') end) end)
              keyPress('msi', 'b')
            end)",
        )
        .await;
        t.run("Ctrl+Alt+F9").await.unwrap();
        let ids: Vec<_> = t.take_requests().into_iter().map(|r| r.request_id).collect();
        let (first, second) = (&ids[0], &ids[1]);
        assert!(second.starts_with("F9=") && second.len() == 6, "{second}");
        assert_eq!(*first, format!("{second}-th=0-t=msi"));
    });
}
