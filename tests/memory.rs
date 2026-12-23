use serde_json::{json, Value};
use shinian::{library::Settings, *};

fn library() -> Settings {
    Settings::default()
        .select(std::env::temp_dir().join(uuid()), "create")
        .unwrap()
}
fn add(db: &mut rusqlite::Connection, text: &str) -> Value {
    capture(
        db,
        "manual",
        json!({"content":text,"request_id":uuid(),"type":"模板"}),
    )
    .unwrap()["id"]
        .clone()
}

#[test]
fn full_text_tracks_edits_and_old_records() {
    let mut db = library().open().unwrap();
    let id = add(&mut db, &format!("{}Rust 搜索优化目标", "前".repeat(200)));
    db.execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<2100)
        INSERT INTO item(id,author,request,digest,body,created_at,updated_at)
        SELECT 'extra'||x,'human','extra'||x,x,'{\"content\":\"无关内容\",\"type\":\"模板\"}','2099','2099' FROM n").unwrap();
    let find = |q: &str| list(&db, "reuse", &json!({"query":q})).unwrap()["items"].clone();
    assert_eq!(find("优化目 RUST")[0]["id"], id);
    assert!(db.table_exists(None, "search_text").unwrap());
    change(
        &db,
        &json!({"id":id,"revision":1,"action":"edit","content":"新的文字"}),
    )
    .unwrap();
    assert_eq!(find("优化目"), json!([]));
    assert_eq!(find("新的文")[0]["id"], id);
    assert_eq!(find("文字")[0]["id"], id);
    change(&db, &json!({"id":id,"revision":2,"action":"trash"})).unwrap();
    assert_eq!(find("新的文"), json!([]));
}

#[test]
fn usage_cursors_and_stars() {
    let mut db = library().open().unwrap();
    let a = add(&mut db, "first");
    let b = add(&mut db, "second");
    for id in [&a, &a, &b] {
        record_use(&db, id.as_str().unwrap()).unwrap();
    }
    let mut params = json!({"limit":1,"filters":{"usage":"frequent"}});
    let page = list(&db, "all", &params).unwrap();
    assert_eq!(page["items"][0]["id"], a);
    assert_eq!(page["items"][0]["uses"], 2);
    params["cursor"] = page["next_cursor"].clone();
    assert_eq!(list(&db, "all", &params).unwrap()["items"][0]["id"], b);
    let page = list(&db, "reuse", &json!({"filters":{"usage":"recent"}})).unwrap();
    assert!(page["items"][0]["last_used"].is_number());
}

#[test]
fn discovery_and_timeline() {
    let mut db = library().open().unwrap();
    let a = add(&mut db, "如何优化中文搜索？");
    let b = add(&mut db, "如何优化中文搜索？");
    add(&mut db, "如何优化中文搜索速度？");
    let links = related_items(&db, a.as_str().unwrap(), 3).unwrap();
    assert_eq!(links[0]["id"], b);
    assert_eq!(links[1]["reason"], "高度相似");
    let today_data = discovery_page(&db, "suggestions", 0).unwrap();
    assert!(today_data["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["kind"] == "合并"));
    change(
        &db,
        &json!({"id":a,"revision":1,"action":"question","value":"open"}),
    )
    .unwrap();
    assert_eq!(
        discovery_page(&db, "questions", 0).unwrap()["items"][0]["id"],
        a
    );
    change(
        &db,
        &json!({"id":a,"revision":2,"action":"thought","value":"证据","content":"测量结果"}),
    )
    .unwrap();
    assert_eq!(
        list(&db, "all", &json!({"query":"测量结果"})).unwrap()["items"][0]["id"],
        a
    );
    change(
        &db,
        &json!({"id":a,"revision":3,"action":"question","value":"resolved"}),
    )
    .unwrap();
    assert_eq!(
        discovery_page(&db, "questions", 0).unwrap()["items"],
        json!([])
    );
    assert_eq!(
        get(&db, a.as_str().unwrap(), false).unwrap()["thoughts"][0]["text"],
        "测量结果"
    );
}

#[test]
fn draft_roundtrip() {
    let config = library();
    let value = json!({"content":"示例","png":"abc"});
    config.write_draft(&value).unwrap();
    assert_eq!(config.read_draft().unwrap(), value);
    assert_eq!(library().read_draft().unwrap(), Value::Null);
    config.write_draft(&Value::Null).unwrap();
    assert_eq!(config.read_draft().unwrap(), Value::Null);
}

#[test]
fn archive_preserves_thoughts_and_tracking() {
    let mut db = library().open().unwrap();
    let id = add(&mut db, "问题").as_str().unwrap().to_owned();
    change(
        &db,
        &json!({"id":id,"revision":1,"action":"question","value":"open"}),
    )
    .unwrap();
    change(
        &db,
        &json!({"id":id,"revision":2,"action":"thought","value":"结论","content":"结论正文"}),
    )
    .unwrap();
    let root = archive::export(&db, &std::env::temp_dir(), Some(&id)).unwrap();
    let restored = library().open().unwrap();
    archive::import(
        &restored,
        std::path::Path::new(root.as_str().unwrap()),
        Some(&json!({})),
    )
    .unwrap();
    let record = get(&restored, &id, false).unwrap();
    assert_eq!(record["question"], "open");
    assert_eq!(record["thoughts"][0]["text"], "结论正文");
}

#[test]
fn question_lifecycle_archive_trash_restore_and_undo() {
    let mut db = library().open().unwrap();
    let id = add(&mut db, "明天去哪？");
    let act = |revision: i32, action: &str, value: Value| {
        change(
            &db,
            &json!({"id":id,"revision":revision,"action":action,"value":value}),
        )
        .unwrap()
    };
    act(1, "question", json!("open"));
    act(2, "question", Value::Null);
    let restored = get(&db, id.as_str().unwrap(), false).unwrap();
    assert!(restored.get("question").is_none());
    assert_eq!(
        discovery_page(&db, "suggestions", 0).unwrap()["items"][0]["kind"],
        "追踪"
    );
    act(3, "question", json!("open"));
    act(4, "archive", Value::Null);
    assert_eq!(today(&db).unwrap()["picks"], json!([]));
    assert_eq!(
        discovery_page(&db, "questions", 0).unwrap()["items"][0]["archived"],
        true
    );
    act(5, "trash", Value::Null);
    assert_eq!(today(&db).unwrap()["questionCount"], 0);
    act(6, "restore", Value::Null);
    assert_eq!(today(&db).unwrap()["questionCount"], 1);
}

#[test]
fn paged_suggestions_and_questions() {
    let mut db = library().open().unwrap();
    for n in 0..14 {
        let id = capture(
            &mut db,
            "manual",
            json!({"request_id":uuid(),"content":format!("{} 请你扮演测试者",n)}),
        )
        .unwrap()["id"]
            .clone();
        change(
            &db,
            &json!({"id":id,"action":"question","revision":1,"value":"open"}),
        )
        .unwrap();
    }
    for kind in ["questions", "suggestions"] {
        let first = discovery_page(&db, kind, 0).unwrap();
        let second = discovery_page(&db, kind, 10).unwrap();
        assert_eq!(first["items"].as_array().unwrap().len(), 10);
        assert_eq!(second["items"].as_array().unwrap().len(), 4);
        assert_eq!(first["more"], true);
        assert_eq!(second["more"], false);
        assert!(first["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| !second["items"].as_array().unwrap().contains(x)));
    }
    assert_eq!(
        discovery_page(&db, "suggestions", 0).unwrap()["items"][0]["kind"],
        "Prompt"
    );
}

#[test]
fn incomplete_index_falls_back_and_desktop_repairs_it() {
    let settings = library();
    let mut db = settings.open().unwrap();
    db.execute_batch("DROP TRIGGER search_insert").unwrap();
    let id = add(&mut db, "测试缺失索引");
    let query = json!({"query":"缺失索引"});
    assert_eq!(list(&db, "all", &query).unwrap()["items"][0]["id"], id);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name='search_insert'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let mut pool = shinian::library::CachedDb::default();
    let repaired = pool.open(&settings).unwrap();
    assert_eq!(list(repaired, "all", &query).unwrap()["items"][0]["id"], id);
    assert_eq!(
        repaired
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE name='search_insert'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn corrupt_draft_is_preserved_when_read_fails() {
    let config = library();
    config.write_draft(&json!({"content":"test"})).unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("Shinian")
        .join(format!("quick-{}.draft", config.library_id));
    std::fs::write(&path, b"dpapi:broken").unwrap();
    assert!(config.read_draft().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"dpapi:broken");
    config.write_draft(&Value::Null).unwrap();
}

#[test]
fn old_duplicates_outside_recent_window_and_new_writes() {
    let settings = library();
    let mut db = settings.open().unwrap();
    let a = add(&mut db, "中文相似内容检索示例");
    for i in 0..90 {
        add(&mut db, &format!("无关信息{i}"));
    }
    let b = add(&mut db, "中文相似内容检索示例");
    let reader = settings.open_reader().unwrap();
    let handle =
        std::thread::spawn(move || related_items(&reader, b.as_str().unwrap(), 5).unwrap());
    add(&mut db, "并发写入");
    assert_eq!(handle.join().unwrap()[0]["id"], a);
}

#[test]
fn version_eight_upgrade_preserves_usage() {
    let settings = library();
    let mut db = settings.open().unwrap();
    let id = add(&mut db, "版本迁移");
    record_use(&db, id.as_str().unwrap()).unwrap();
    db.execute_batch("PRAGMA user_version=8").unwrap();
    drop(db);
    let db = settings.open().unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        9
    );
    assert_eq!(
        list(&db, "reuse", &json!({"filters":{"usage":"frequent"}})).unwrap()["items"][0]["uses"],
        1
    );
}

#[test]
fn read_authorized_agent_search_leaves_schema_untouched() {
    let mut settings = library();
    let mut db = settings.open().unwrap();
    let id = add(&mut db, "只读连接验证");
    db.execute_batch("DROP TRIGGER search_update; PRAGMA user_version=8;")
        .unwrap();
    settings.read = true;
    settings.write = false;
    assert!(settings.open_reader().unwrap().is_readonly("main").unwrap());
    assert_eq!(
        agent(&settings, "search", json!({"query":"只读连接"})).unwrap()["items"][0]["id"],
        id
    );
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='search_update'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
