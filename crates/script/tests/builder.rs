mod common;

use common::{Test, run};
use script::{Answer, PromptService};

const CONFIG: &str = r#"-- All functions: https://akoidan.github.io/hotkey-hub
config{
  ips = {
    pc1 = "K7QM-2XRD",
    ["my pc"] = "192.168.1.20",
  },
}

shortcut("Alt+1", "Left click", function()
  mouseClick("pc1")
end)

shortcut("Ctrl+Shift+F5", "Press ctrl+c", function()
  keyPress("pc1", "c", {holdKeys = {"control"}})
end)

shortcut("Alt+2", "Type text", function()
  typeText("my pc", "say \"hi\" \\ привіт")
end)

shortcut("Alt+3", "Start a.exe", function()
  launchExe("my pc", "C:\\b c\\a.exe")
end)
"#;

fn text(text: &str) -> Answer {
    Answer::Text(text.to_owned())
}

#[test]
fn a_config_from_answers() {
    run(async {
        let t = Test::empty().await;
        let agent = client::HttpAgent::new(t.dir.path()).unwrap();
        let prompts = PromptService::new(t.ui.clone());
        let path = t.dir.path().join("new/config.lua");
        let address = |name: &str| t.header.split_once(&format!("{name} = \"")).unwrap().1.split('"').next().unwrap();
        let (msi, old) = (address("msi").to_owned(), address("OLD").to_owned());
        let (yes, no) = (|| Answer::Confirm(true), || Answer::Confirm(false));
        let mut answers = vec![
            // the paired one
            Answer::Index(0),
            text("pc1"),
            Answer::Indexes(vec![0]),
            text("1"),
            Answer::Index(0),
            yes(),
            // the same PC, and a key that doesn't exist
            Answer::Index(0),
            Answer::Indexes(vec![1, 2]),
            text("nope"),
            text("F5"),
            Answer::Index(2),
            text("Ctrl+C"),
            yes(),
            // another one, with a wrong address, a used name, no held key and a used shortcut
            Answer::Index(1),
            text("123.123.12"),
            // nobody is there, and an old version
            text("127.0.0.1:1"),
            text(&old),
            text(&msi),
            text("pc1"),
            text("my pc"),
            Answer::Indexes(vec![]),
            Answer::Indexes(vec![0]),
            text("1"),
            Answer::Indexes(vec![0]),
            text("2"),
            Answer::Index(3),
            text("say \"hi\" \\ привіт"),
            yes(),
            Answer::Index(1),
            Answer::Indexes(vec![0]),
            text("3"),
            Answer::Index(4),
            text("\"C:\\b c\\a.exe\""),
            no(),
        ];
        answers.reverse();
        *t.ui.answers.lock().unwrap() = answers;
        script::create_config(&prompts, &agent, &path, "types").await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), CONFIG.replace("192.168.1.20", &msi));
        assert!(t.ui.answers.lock().unwrap().is_empty());
        let types = path.with_file_name("hotkey-hub.d.lua");
        assert_eq!(std::fs::read_to_string(&types).unwrap(), "types");

        script::update_types(&path, "new types");
        assert_eq!(std::fs::read_to_string(&types).unwrap(), "new types");
        std::fs::remove_file(&types).unwrap();
        script::update_types(&path, "new types");
        assert!(!types.exists());
    });
}

/// Every action makes Lua that works.
#[test]
fn the_config_runs() {
    run(async {
        let t = Test::empty().await;
        let shortcuts =
            CONFIG.split_once("\n}\n").unwrap().1.replace("\"pc1\"", "\"msi\"").replace("\"my pc\"", "\"msi\"");
        let t = {
            drop(t);
            Test::new(&shortcuts).await
        };
        for keys in ["Alt+1", "Ctrl+Shift+F5", "Alt+2", "Alt+3"] {
            t.script.on_hotkey(t.script.hotkey_id(keys).unwrap()).await.unwrap();
        }
        let requests = t.requests.lock().unwrap();
        let urls: Vec<_> = requests.iter().map(|request| request.url.as_str()).collect();
        assert_eq!(urls, ["/mouse/click", "/keyboard/key-press", "/keyboard/type-text", "/process"]);
        assert_eq!(requests[2].body["text"], "say \"hi\" \\ привіт");
        assert_eq!(requests[3].body["path"], "C:\\b c\\a.exe");
    });
}
