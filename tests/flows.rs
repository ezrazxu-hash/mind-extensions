use serde_json::{json, Value};
use shinian::{library::Settings, *};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

fn library() -> Settings {
    Settings::default()
        .select(std::env::temp_dir().join(uuid()), "create")
        .unwrap()
}

#[test]
fn inbox_programs_cover_all_pages_and_exclude_archived_and_deleted() {
    let mut db = library().open().unwrap();
    for (i, app) in ["Code", "Code", "Browser", "Other", ""].iter().enumerate() {
        let input = json!({"request_id":i.to_string(),"content":"test","source":{"app":app}});
        let receipt = capture(&mut db, "agent", input).unwrap();
        if i == 2 || i == 3 {
            let action = if i == 2 { "archive" } else { "trash" };
            change(
                &db,
                &json!({"id":receipt["id"],"revision":1,"action":action}),
            )
            .unwrap();
        }
    }
    assert_eq!(
        inbox_sources(&db).unwrap(),
        vec![("Agent".into(), 1), ("Code".into(), 2)]
    );
    let mut params = json!({"filters":{"source":"Code"},"limit":1});
    let first = list(&db, "inbox", &params).unwrap();
    params["cursor"] = first["next_cursor"].clone();
    let second = list(&db, "inbox", &params).unwrap();
    assert_ne!(first["items"][0]["id"], second["items"][0]["id"]);
    for page in [first, second] {
        assert_eq!(page["items"][0]["source"]["app"], "Code");
    }
}

#[test]
fn archive_search_trash_restore() {
    let cfg = library();
    let mut db = cfg.open().unwrap();
    let mut v = json!({"content":"  Session\r\n    C++ a_b % \"","request_id":"1","source":{"app":"VS Code"},"context":{"project":"demo"}});
    let receipt = capture(&mut db, "agent", v.clone()).unwrap();
    let id = receipt["id"].as_str().unwrap();
    let edit = json!({"action":"edit","id":id,"revision":1,"content":v["content"],"note":"两个项目需共享登录"});
    change(&db, &edit).unwrap();
    assert_eq!(change(&db, &edit), Err("REVISION_CONFLICT"));
    let action = |name: &str, rev: i64| json!({"id":id,"revision":rev,"action":name});
    change(&db, &action("archive", 2)).unwrap();
    drop(db);
    let mut db = cfg.open().unwrap();
    for q in [
        "共享登录",
        "共享 登录",
        "登录",
        "c++ a_b % \" demo",
        "session 登录",
    ] {
        let search = json!({"query":q,"filters":{"source":"VS Code"}});
        assert_eq!(list(&db, "all", &search).unwrap()["items"][0]["id"], id);
        assert_eq!(list(&db, "inbox", &search).unwrap()["items"], json!([]));
    }
    change(&db, &action("trash", 3)).unwrap();
    assert_eq!(get(&db, id, false), Err("NOT_FOUND"));
    assert_eq!(list(&db, "all", &json!({})).unwrap()["items"], json!([]));
    assert_eq!(capture(&mut db, "agent", v.clone()).unwrap(), receipt);
    change(&db, &action("restore", 4)).unwrap();
    let record = get(&db, id, false).unwrap();
    assert_eq!(record["status"], "archived");
    assert_eq!(record["content"], v["content"]);
    change(&db, &action("unarchive", 5)).unwrap();
    change(&db, &action("trash", 6)).unwrap();
    change(&db, &action("purge", 7)).unwrap();
    assert_ne!(capture(&mut db, "agent", v.clone()).unwrap()["id"], id);
    v["content"] = json!("　 \r\n");
    assert_eq!(capture(&mut db, "quick", v), Err(INVALID));
}

#[test]
fn failed_snapshot_retries_and_concurrent_replay() {
    let cfg = library();
    let mut db = cfg.open().unwrap();
    let snapshot = json!({"request_id":"stable","content":"  A\r\n"});
    db.execute_batch("PRAGMA query_only=ON").unwrap();
    assert_eq!(
        capture(&mut db, "flash", snapshot.clone()),
        Err("WRITE_FAILED")
    );
    assert_eq!(list(&db, "inbox", &json!({})).unwrap()["items"], json!([]));
    let second = cfg.open().unwrap();
    let first = cfg.open().unwrap();
    let replay = |mut db: rusqlite::Connection, data: Value| {
        std::thread::spawn(move || capture(&mut db, "flash", data).unwrap())
    };
    let a = replay(first, snapshot);
    let b = replay(second, json!({"content":"  A\r\n","request_id":"stable"}));
    let receipt = a.join().unwrap();
    assert_eq!(receipt, b.join().unwrap());
    assert_eq!(
        list(&db, "inbox", &json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        get(&db, receipt["id"].as_str().unwrap(), false).unwrap()["content"],
        "  A\r\n"
    );
}

#[test]
fn image_flash_migrates_and_follows_record_lifecycle() {
    let cfg = library();
    let mut db = cfg.open().unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 1)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let v = json!({"request_id":"image-1","content":"图片 · 2 × 1"});
    let receipt = flash(&mut db, v.clone(), Some(&png)).unwrap();
    let id = receipt["id"].as_str().unwrap();
    assert_eq!(flash(&mut db, v.clone(), Some(&png)).unwrap(), receipt);
    assert_eq!(
        flash(&mut db, v, Some(b"different")),
        Err("REQUEST_CONFLICT")
    );
    assert_eq!(
        capture(
            &mut db,
            "agent",
            json!({"request_id":"2","content":"image","format":"image"})
        ),
        Err(INVALID)
    );
    let summary = list(&db, "inbox", &json!({})).unwrap();
    assert_eq!(summary["items"][0]["format"], "image");
    assert!(summary["items"][0].get("png").is_none());
    change(
        &db,
        &json!({"action":"edit","id":id,"revision":1,"content":"截图","note":"背景"}),
    )
    .unwrap();
    change(&db, &json!({"action":"trash","id":id,"revision":2})).unwrap();
    let next = cfg
        .select(std::env::temp_dir().join(uuid()), "migrate")
        .unwrap();
    let db = next.open().unwrap();
    assert_eq!(get(&db, id, false), Err("NOT_FOUND"));
    assert_eq!(image_bytes(&db, id).unwrap(), png);
    change(&db, &json!({"action":"restore","id":id,"revision":3})).unwrap();
    assert_eq!(get(&db, id, false).unwrap()["note"], "背景");
    change(&db, &json!({"action":"trash","id":id,"revision":4})).unwrap();
    change(&db, &json!({"action":"purge","id":id,"revision":5})).unwrap();
    assert!(image_bytes(&db, id).is_err());
}

#[test]
fn migration_and_paging() {
    let mut cfg = library();
    cfg.write = true;
    cfg.read = true;
    for n in 0..3 {
        agent(
            &cfg,
            "capture",
            json!({"request_id":n.to_string(),"content":"原文"}),
        )
        .unwrap();
    }
    assert!(cfg.select(cfg.path.clone(), "migrate").is_err());
    let next = cfg
        .select(std::env::temp_dir().join(uuid()), "migrate")
        .unwrap();
    let first = agent(&cfg, "list_inbox", json!({"limit":2})).unwrap();
    let page = agent(&next, "list_inbox", json!({"cursor":first["next_cursor"]})).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert!(page["next_cursor"].is_null());
    assert_ne!(first["items"][1]["id"], page["items"][0]["id"]);
    assert_eq!(
        first,
        agent(&next, "list_inbox", json!({"limit":2})).unwrap()
    );
}

#[test]
fn cli_permissions_replay_and_errors() {
    let mut cfg = library();
    let root = std::env::temp_dir().join(uuid());
    fs::create_dir_all(root.join("Shinian")).unwrap();
    let run = |cfg: &Settings, cmd: &str, input: &str| -> Value {
        fs::write(
            root.join("Shinian/settings.json"),
            serde_json::to_vec(cfg).unwrap(),
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_shinian"))
            .env("LOCALAPPDATA", &root)
            .arg(cmd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), result["ok"] == true);
        result
    };
    let input = r#"{"request_id":"req","content":"共享登录","format":"markdown"}"#;
    assert_eq!(run(&cfg, "capture", input)["code"], "FORBIDDEN");
    cfg.write = true;
    let receipt = run(&cfg, "capture", input);
    assert_eq!(receipt["ok"], true);
    assert_eq!(run(&cfg, "capture", input), receipt);
    assert_eq!(
        run(&cfg, "capture", &input.replace("共享登录", "B"))["code"],
        "REQUEST_CONFLICT"
    );
    assert_eq!(run(&cfg, "capture", "{")["code"], INVALID);
    assert_eq!(
        run(&cfg, "capture", &input.replace("format", "note"))["code"],
        INVALID
    );
    assert_eq!(run(&cfg, "list_inbox", "{}")["code"], "FORBIDDEN");
    cfg.read = true;
    assert_eq!(
        run(&cfg, "search", r#"{"query":"登录"}"#)["items"][0]["id"],
        receipt["id"]
    );
    cfg.read = false;
    assert_eq!(
        run(&cfg, "get_item", "{}"),
        json!({"ok":false,"code":"FORBIDDEN","retryable":false})
    );
}
