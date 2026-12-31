mod common;

use common::{Test, run};
use serde_json::{Value, json};

fn shortcut(code: &str) -> String {
    format!("config{{ips = IPS}}\nshortcut('Alt+1', 'x', function() {code} end)")
}

/// `path = data` of every sent file, and the URL.
async fn upload(t: &Test, code: &str) -> (Vec<String>, String) {
    t.load(&shortcut(code)).await.unwrap();
    t.take_requests();
    t.run("Alt+1").await.unwrap();
    let request = t.take_requests().remove(0);
    let text = |file: &Value| format!("{} = {}", file["path"].as_str().unwrap(), file["data"].as_str().unwrap());
    (request.body.as_array().unwrap().iter().map(text).collect(), request.url)
}

#[test]
fn uploads_files_with_every_kind_of_source_and_target() {
    run(async {
        let t = Test::empty().await;
        std::fs::write(t.dir.path().join("a.txt"), "disk").unwrap();
        for (file, expected) in [
            ("srcPath = 'a.txt'", "a.txt = disk"),
            ("srcPath = 'a.txt', destPath = 'b.txt'", "b.txt = disk"),
            ("srcPath = 'a.txt', destPath = 'maps/town/'", "maps/town/a.txt = disk"),
            ("srcPath = 'a.txt', destPath = 'C:/games/'", "C:/games/a.txt = disk"),
            ("srcPath = 'a.txt', destPath = 'C:\\\\games\\\\\"ї\" b.txt'", "C:/games/\"ї\" b.txt = disk"),
            ("srcBin = 'text', destPath = '/home/me/b.txt'", "/home/me/b.txt = text"),
            ("srcBin = '\\0\\255\\n', destPath = 'b'", "b = \\x00\\xff\\n"),
            ("srcBin = '', destPath = 'b'", "b = "),
            ("srcB64 = 'AP8=', destPath = 'b'", "b = \\x00\\xff"),
        ] {
            for list in [format!("{{{{{file}}}}}"), format!("{{{file}}}")] {
                let sent = upload(&t, &format!("uploadFile('msi', {list})")).await;
                assert_eq!(sent, (vec![expected.to_owned()], "/file".to_owned()), "{list}");
            }
        }
        let full = t.dir.path().join("a.txt").to_str().unwrap().replace('\\', "/");
        assert_eq!(upload(&t, &format!("uploadFile('msi', {{{{srcPath = '{full}'}}}})")).await.0, ["a.txt = disk"]);
    });
}

#[test]
fn uploads_folders_and_options() {
    run(async {
        let t = Test::empty().await;
        let games = t.dir.path().join("games");
        std::fs::create_dir_all(games.join("maps/big town")).unwrap();
        std::fs::create_dir_all(games.join("empty")).unwrap();
        std::fs::write(games.join("a.txt"), "1").unwrap();
        std::fs::write(games.join("maps/big town/b.txt"), "2").unwrap();
        let (files, _) = upload(&t, "uploadFile('msi', {{srcPath = 'games'}})").await;
        assert_eq!(files, ["games/a.txt = 1", "games/empty/ = ", "games/maps/big town/b.txt = 2"]);
        let (files, _) = upload(&t, "uploadFile('msi', {{srcPath = 'games/', destPath = 'C:/target'}})").await;
        assert_eq!(files, ["C:/target/a.txt = 1", "C:/target/empty/ = ", "C:/target/maps/big town/b.txt = 2"]);

        t.load(&shortcut(
            "local saved = uploadFile('msi', {{srcPath = 'games', user = 'bob', permissions = '755'},
                {srcBin = 'x', destPath = 'c'}}, {overwrite = true})
            assert(#saved == 4 and saved[4].path == '/pc/c' and saved[4].size == 1)",
        ))
        .await
        .unwrap();
        t.take_requests();
        t.run("Alt+1").await.unwrap();
        let request = t.take_requests().remove(0);
        assert_eq!(request.url, "/file?overwrite=true");
        let headers: Vec<_> = (0..4).map(|i| (&request.body[i]["mode"], &request.body[i]["user"])).collect();
        let (mode, user) = (&json!("755"), &json!("bob"));
        assert_eq!(headers, [(mode, user), (&Value::Null, user), (mode, user), (&Value::Null, &Value::Null)]);
    });
}

#[test]
fn wrong_uploads_are_explained() {
    run(async {
        let t = Test::empty().await;
        for (files, expected) in [
            ("{}", "no files to upload"),
            ("{destPath = 'a'}", "file 1: it needs exactly one of"),
            ("{{destPath = 'a'}}", "file 1: it needs exactly one of srcPath, srcBin and srcB64"),
            ("{{srcBin = 'a', srcB64 = 'a', destPath = 'a'}}", "exactly one of"),
            ("{{srcBin = 'a'}}", "destPath should have a file name"),
            ("{{srcBin = 'a', destPath = 'a/'}}", "destPath should have a file name"),
            ("{{srcB64 = '!', destPath = 'a'}}", "isn't valid base64"),
            ("{{srcBin = 'a', destPath = 'a'}, {srcPath = 'nope.txt'}}", "file 2: Unable to read"),
            ("{{srcpath = 'a'}}", "unknown field `srcpath`"),
        ] {
            t.load(&shortcut(&format!("uploadFile('msi', {files})"))).await.unwrap();
            t.take_requests();
            let error = t.error("Alt+1").await;
            assert!(error.contains(expected) && error.starts_with("config.lua:2: uploadFile: "), "{files}: {error}");
            assert!(t.take_requests().is_empty(), "{files}");
        }
    });
}
