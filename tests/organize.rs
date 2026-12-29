use serde_json::{json, Value};
use shinian::{
    library::Settings,
    organize::{run, scan, Delivery},
    *,
};
use std::{fs, path::Path};

fn library() -> Settings {
    Settings::default()
        .select(std::env::temp_dir().join(uuid()), "create")
        .unwrap()
}
fn add(db: &mut rusqlite::Connection) -> Value {
    capture(db, "manual", json!({"request_id":uuid(),"content":"原文"})).unwrap()["id"].clone()
}
#[test]
fn tags_and_stages() {
    let db = &mut library().open().unwrap();
    let a = add(db);
    let b = add(db);
    for id in [&a, &b] {
        change(
            db,
            &json!({"id":id,"revision":1,"action":"tags","tags":[" #＃ Demo ","demo"]}),
        )
        .unwrap();
    }
    assert_eq!(
        run(db, "tag_save", &json!({"name":"DEMO"})),
        Err("DUPLICATE_TAG")
    );
    assert_eq!(organize::tag_name("a，b"), Err("INVALID_TAG"));
    change(
        db,
        &json!({"id":b,"revision":2,"action":"stage","value":"incubating"}),
    )
    .unwrap();
    change(db, &json!({"id":b,"revision":3,"action":"archive"})).unwrap();
    let tags = run(db, "tags", &json!({})).unwrap();
    assert_eq!(tags[0]["visible"], 1);
    assert_eq!(tags[0]["total"], 2);
    let id = &tags[0]["id"];
    run(db, "tag_save", &json!({"id":id,"name":"新标签"})).unwrap();
    assert_eq!(
        list(db, "tag", &json!({"filters":{"tag":id}})).unwrap()["items"][0]["id"],
        a
    );
    assert_eq!(
        list(db, "all", &json!({"query":"新标签"})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    run(db, "tag_delete", &json!({"id":id})).unwrap();
    change(db, &json!({"id":b,"revision":4,"action":"unarchive"})).unwrap();
    let item = get(db, b.as_str().unwrap(), false).unwrap();
    assert_eq!(item["status"], "incubating");
    assert_eq!(item["tags"], json!([]));
    assert_eq!(item["content"], "原文");
}
#[test]
fn delivery_review_and_tasks() {
    let mut cfg = library();
    cfg.review = "daily".into();
    let mut db = cfg.open().unwrap();
    let a = add(&mut db);
    let b = add(&mut db);
    let c = add(&mut db);
    change(&db, &json!({"id":a,"revision":1,"action":"star"})).unwrap();
    change(&db, &json!({"id":c,"revision":1,"action":"archive"})).unwrap();
    for id in [&b, &c] {
        run(
            &db,
            "schedule",
            &json!({"id":id,"due":"2099-01-01T00:00:00Z"}),
        )
        .unwrap();
    }
    db.execute("UPDATE reminder SET due='2000-01-01T00:00:00Z'", [])
        .unwrap();
    drop(db);
    let db = cfg.open().unwrap();
    assert_eq!(
        scan(&db, &cfg),
        Ok(Delivery {
            total: 2,
            review: true,
            ..Default::default()
        })
    );
    assert_eq!(scan(&cfg.open().unwrap(), &cfg), Ok(Delivery::default()));
    assert_eq!(run(&db, "review", &json!({})).unwrap(), json!([b, a]));
    assert_eq!(
        list(&db, "starred", &json!({})).unwrap()["items"][0]["id"],
        a
    );
    run(
        &db,
        "schedule",
        &json!({"id":b,"due":"2099-01-02T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(scan(&db, &cfg), Ok(Delivery::default()));
    db.execute(
        "UPDATE reminder SET due='2000-01-02T00:00:00Z' WHERE state='scheduled'",
        [],
    )
    .unwrap();
    assert_eq!(
        scan(&db, &cfg),
        Ok(Delivery {
            total: 1,
            ..Default::default()
        })
    );
    run(&db, "task_create", &json!({"id":c,"description":"下一步"})).unwrap();
    let detail = || get(&db, c.as_str().unwrap(), false).unwrap();
    let id = detail()["tasks"][0]["id"].clone();
    run(&db, "task_state", &json!({"id":id,"state":"done"})).unwrap();
    assert_eq!(detail()["status"], "archived");
    assert_eq!(detail()["reminder"]["state"], "due");
    run(&db, "task_state", &json!({"id":id,"state":"pending"})).unwrap();
    change(&db, &json!({"id":c,"revision":2,"action":"trash"})).unwrap();
    assert_eq!(list(&db, "tasks", &json!({})).unwrap()["items"], json!([]));
    change(&db, &json!({"id":c,"revision":3,"action":"restore"})).unwrap();
    assert_eq!(detail()["reminder"]["state"], "inactive");
    assert!(detail()["tasks"][0]["completed"].is_null());
}
#[test]
fn snapshot_round_trip() {
    let cfg = library();
    let db = cfg.open().unwrap();
    let html="<html><head><title>讨论</title></head><body>可检索<script>bad()</script><img src='https://example.com'></body></html>";
    let file = cfg.path.join("chat.html");
    fs::write(&file, html).unwrap();
    let id = archive::attach(&db, None, &file).unwrap();
    let id = id.as_str().unwrap();
    let item = get(&db, id, false).unwrap();
    assert_eq!(item["title"], "讨论");
    assert_eq!(item["assets"][0]["text"], "可检索");
    assert_eq!(
        list(&db, "all", &json!({"query":"可检索"})).unwrap()["items"][0]["id"],
        id
    );
    run(&db, "task_create", &json!({"id":id,"description":"继续"})).unwrap();
    run(
        &db,
        "schedule",
        &json!({"id":id,"due":"2099-01-01T00:00:00Z"}),
    )
    .unwrap();
    let dir = archive::export(&db, &cfg.path, None).unwrap();
    let dir = Path::new(dir.as_str().unwrap());
    assert_eq!(archive::import(&db, dir, None).unwrap()[0]["state"], "same");
    let dest = library().open().unwrap();
    assert_eq!(
        archive::import(&dest, dir, None).unwrap()[0]["state"],
        "new"
    );
    assert!(get(&dest, id, false).is_err());
    assert_eq!(
        archive::import(&dest, dir, Some(&json!({}))).unwrap()[0]["state"],
        "imported"
    );
    let restored = get(&dest, id, false).unwrap();
    assert_eq!(restored["tasks"][0]["description"], "继续");
    assert_eq!(restored["reminder"]["state"], "inactive");
    assert_eq!(
        archive::asset(&dest, restored["assets"][0]["id"].as_str().unwrap()).unwrap(),
        html.as_bytes()
    );
    change(&dest, &json!({"id":id,"action":"star","revision":1})).unwrap();
    assert_eq!(
        archive::import(&dest, dir, None).unwrap()[0]["state"],
        "conflict"
    );
    let choices = json!({(id):true});
    assert_eq!(
        archive::import(&dest, dir, Some(&choices)).unwrap()[0]["state"],
        "imported"
    );
    assert_eq!(
        list(&dest, "tasks", &json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    fs::write(dir.join(id).join("snapshot.html"), "changed").unwrap();
    assert_eq!(
        archive::import(&db, dir, None).unwrap()[0]["state"],
        "damaged"
    );
}

#[test]
fn upgrades_v1_and_limits_each_round() {
    let path = std::env::temp_dir().join(uuid());
    fs::create_dir(&path).unwrap();
    let mut db = rusqlite::Connection::open(path.join("items.db")).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.execute("INSERT INTO library VALUES(?)", [uuid()])
        .unwrap();
    let first = add(&mut db);
    drop(db);
    let cfg = Settings::default().select(path.clone(), "open").unwrap();
    let mut db = cfg.open().unwrap();
    assert!(fs::read_dir(path)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("backup-v1-")));
    assert_eq!(
        get(&db, first.as_str().unwrap(), false).unwrap()["content"],
        "原文"
    );
    for _ in 0..11 {
        add(&mut db);
    }
    let round = run(&db, "review", &json!({})).unwrap();
    assert_eq!(round.as_array().unwrap().len(), 10);
    change(&db, &json!({"id":round[0],"action":"review","revision":1})).unwrap();
    let next = run(&db, "review", &json!({})).unwrap();
    assert!(!next.as_array().unwrap().contains(&round[0]));
}

#[test]
fn direct_creation_and_cancellation_keep_the_source() {
    let mut db = library().open().unwrap();
    let create = |db: &mut rusqlite::Connection, plan: Value| {
        capture(
            db,
            "manual",
            json!({"request_id":uuid(),"content":"测试记录","plan":plan}),
        )
    };
    assert_eq!(
        create(
            &mut db,
            json!({"op":"schedule","due":"2000-01-01T00:00:00Z"})
        ),
        Err("PAST_DUE")
    );
    assert_eq!(list(&db, "inbox", &json!({})).unwrap()["items"], json!([]));
    let star = create(&mut db, json!({"op":"star"})).unwrap();
    assert_eq!(
        list(&db, "starred", &json!({})).unwrap()["items"][0]["id"],
        star["id"]
    );
    let source = create(&mut db, json!({"op":"task_create","description":"第一个"})).unwrap();
    let id = source["id"].as_str().unwrap();
    run(&db, "task_create", &json!({"id":id,"description":"第二个"})).unwrap();
    let tasks = || get(&db, id, false).unwrap()["tasks"].clone();
    let items = tasks();
    for task in items.as_array().unwrap() {
        run(&db, "task_delete", task).unwrap();
    }
    assert_eq!(tasks(), json!([]));
    assert_eq!(get(&db, id, false).unwrap()["content"], "测试记录");
}

#[test]
fn reminder_methods_and_cancellation() {
    let mut cfg = library();
    cfg.notifications = true;
    let mut db = cfg.open().unwrap();
    for method in ["default", "app", "popup", "system"] {
        let plan = json!({"op":"schedule","due":"2099-01-01T10:00:00Z","method":method});
        let r = capture(
            &mut db,
            "manual",
            json!({"request_id":uuid(),"content":"测试","plan":plan}),
        )
        .unwrap();
        let id = r["id"].as_str().unwrap();
        assert_eq!(get(&db, id, false).unwrap()["reminder"]["method"], method);
    }
    db.execute("UPDATE reminder SET due='2000-01-01T00:00:00Z'", [])
        .unwrap();
    assert_eq!(
        scan(&db, &cfg),
        Ok(Delivery {
            total: 4,
            system: 2,
            popup: 1,
            review: false
        })
    );
    assert_eq!(scan(&db, &cfg), Ok(Delivery::default()));
    for row in list(&db, "reminders", &json!({})).unwrap()["items"]
        .as_array()
        .unwrap()
    {
        run(&db, "done", row).unwrap();
        run(&db, "cancel", row).unwrap();
        assert!(get(&db, row["id"].as_str().unwrap(), false).unwrap()["reminder"].is_null());
    }
}

#[test]
fn quick_star_and_upgrade_from_existing_reminders() {
    let path = std::env::temp_dir().join(uuid());
    fs::create_dir(&path).unwrap();
    let db = rusqlite::Connection::open(path.join("items.db")).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.execute_batch(include_str!("../src/organize.sql"))
        .unwrap();
    db.execute("INSERT INTO library VALUES(?)", [uuid()])
        .unwrap();
    db.execute_batch(
        "INSERT INTO item(id,author,request,digest,body,created_at,updated_at)
        VALUES('old','human','r',X'','{}','2025','2025');
        INSERT INTO reminder VALUES('old','2099-01-01T00:00:00Z','scheduled');",
    )
    .unwrap();
    drop(db);
    let mut db = Settings::default()
        .select(path, "open")
        .unwrap()
        .open()
        .unwrap();
    let r = get(&db, "old", false).unwrap();
    assert_eq!(r["reminder"]["method"], "default");
    assert_eq!(r["reminder"]["state"], "scheduled");
    let r = capture(
        &mut db,
        "quick",
        json!({"request_id":uuid(),"content":"关注","plan":{"op":"star"}}),
    )
    .unwrap();
    assert_eq!(
        list(&db, "starred", &json!({})).unwrap()["items"][0]["id"],
        r["id"]
    );
    assert_eq!(
        list(&db, "unstarred", &json!({})).unwrap()["items"][0]["id"],
        "old"
    );
}

#[test]
fn scheduled_review_returns_when_due_and_can_be_ended() {
    let cfg = library();
    let mut db = cfg.open().unwrap();
    let id = add(&mut db);
    let key = id.as_str().unwrap();
    let tomorrow = chrono::Local::now()
        .date_naive()
        .succ_opt()
        .unwrap()
        .to_string();
    let review = |action: &str, revision: i32, value: Value| {
        change(
            &db,
            &json!({"id":id,"action":action,"revision":revision,"value":value}),
        )
    };
    let queue = |op| run(&db, op, &json!({})).unwrap();
    assert_eq!(review("review", 1, json!("2001-01-01")), Err("REVIEW_DATE"));
    review("review", 1, json!(tomorrow)).unwrap();
    let seen = get(&db, key, false).unwrap()["reviewed"].clone();
    assert!(seen.is_string());
    assert_eq!(queue("review"), json!([]));
    assert_eq!(queue("upcoming"), json!([id]));
    review("reschedule", 2, json!("2099-01-01")).unwrap();
    assert_eq!(
        get(&cfg.open().unwrap(), key, false).unwrap()["reviewed"],
        seen
    );
    db.execute(
        "UPDATE item SET body=json_set(body,'$.next_review',date('now','localtime'))",
        [],
    )
    .unwrap();
    assert_eq!(queue("review"), json!([id]));
    assert_eq!(queue("overview"), json!({"tags":[],"due":0,"upcoming":0,"reviewDue":1}));
    assert_eq!(queue("upcoming"), json!([]));
    review("review", 3, Value::Null).unwrap();
    assert_eq!(queue("overview")["reviewDue"], 0);
    assert_eq!(queue("review"), json!([]));
    review("reschedule", 4, json!(tomorrow)).unwrap();
    change(&db, &json!({"id":id,"action":"archive","revision":5})).unwrap();
    assert_eq!(queue("upcoming"), json!([]));
    change(&db, &json!({"id":id,"action":"unarchive","revision":6})).unwrap();
    assert_eq!(queue("upcoming"), json!([id]));
    assert_eq!(get(&db, key, false).unwrap()["content"], "原文");
}

#[test]
fn recurring_reminders_and_default_popup_method() {
    let mut cfg = library();
    cfg.reminder_method = "popup".into();
    let mut db = cfg.open().unwrap();
    let id = add(&mut db);
    let key = id.as_str().unwrap();

    run(
        &db,
        "schedule",
        &json!({"id":id,"due":"2099-01-01T09:30:00Z","method":"default","repeat":"weekly"}),
    )
    .unwrap();
    let r = get(&db, key, false).unwrap();
    assert_eq!(r["reminder"]["repeat"], "weekly");
    assert_eq!(r["reminder"]["method"], "default");

    db.execute("UPDATE reminder SET due='2020-01-01T09:30:00Z'", [])
        .unwrap();
    assert_eq!(
        scan(&db, &cfg),
        Ok(Delivery {
            total: 1,
            popup: 1,
            system: 0,
            review: false
        })
    );
    assert_eq!(get(&db, key, false).unwrap()["reminder"]["state"], "due");

    // Completing a recurring reminder advances due to a future time and returns to scheduled.
    run(&db, "done", &json!({"id":id})).unwrap();
    let next = get(&db, key, false).unwrap();
    assert_eq!(next["reminder"]["state"], "scheduled");
    assert_eq!(next["reminder"]["repeat"], "weekly");
    assert!(next["reminder"]["due"].as_str().unwrap() > "2020-01-01T09:30:00Z");

    // Invalid repeat value is rejected.
    assert_eq!(
        run(
            &db,
            "schedule",
            &json!({"id":id,"due":"2099-01-01T09:30:00Z","repeat":"hourly"})
        ),
        Err(INVALID)
    );
}

#[test]
fn reuse_prompts_filtering_and_sorting() {
    let db = &mut library().open().unwrap();
    let p1 = capture(
        db,
        "manual",
        json!({
            "request_id": uuid(),
            "title": "代码审查",
            "content": "请审查并发安全",
            "note": "提交前使用",
            "type": "Prompt",
            "stage": "organized",
            "tags": ["开发", "架构"],
            "plan": {"op": "star"}
        }),
    )
    .unwrap()["id"]
        .clone();
    let p2 = capture(
        db,
        "manual",
        json!({
            "request_id": uuid(),
            "title": "Docker 排查",
            "content": "docker logs -f app",
            "type": "代码",
            "stage": "organized"
        }),
    )
    .unwrap()["id"]
        .clone();
    let plain = capture(
        db,
        "manual",
        json!({
            "request_id": uuid(),
            "title": "普通想法",
            "content": "随手记一下"
        }),
    )
    .unwrap()["id"]
        .clone();

    // Prompt saved with stage=organized does not clutter inbox.
    let inbox = list(db, "inbox", &json!({})).unwrap();
    let inbox_ids: Vec<&Value> = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["id"])
        .collect();
    assert_eq!(inbox_ids, vec![&plain]);

    // Reuse view returns only reusable types, starred first.
    let reuse = list(db, "reuse", &json!({})).unwrap();
    let reuse_ids: Vec<&Value> = reuse["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["id"])
        .collect();
    assert_eq!(reuse_ids, vec![&p1, &p2]);
    assert_eq!(reuse["items"][0]["type"], "Prompt");
    assert_eq!(reuse["items"][0]["starred"], true);
    assert_eq!(reuse["items"][0]["tags"], json!(["开发", "架构"]));

    // Filter by type and starred.
    let only_code = list(db, "reuse", &json!({"filters": {"type": "代码"}})).unwrap();
    assert_eq!(only_code["items"].as_array().unwrap().len(), 1);
    assert_eq!(only_code["items"][0]["id"], p2);

    let only_starred = list(db, "reuse", &json!({"filters": {"starred": "1"}})).unwrap();
    assert_eq!(only_starred["items"].as_array().unwrap().len(), 1);
    assert_eq!(only_starred["items"][0]["id"], p1);

    // Pagination on reuse view works cleanly.
    let page1 = list(db, "reuse", &json!({"limit": 1})).unwrap();
    assert_eq!(page1["items"][0]["id"], p1);
    let page2 = list(db, "reuse", &json!({"limit": 1, "cursor": page1["next_cursor"]})).unwrap();
    assert_eq!(page2["items"][0]["id"], p2);
    assert!(page2["next_cursor"].is_null());

    // Search matches by type too.
    let searched = list(db, "reuse", &json!({"query": "prompt 并发"})).unwrap();
    assert_eq!(searched["items"].as_array().unwrap().len(), 1);
    assert_eq!(searched["items"][0]["id"], p1);
}

#[test]
fn task_reminders_and_unified_feed() {
    let mut cfg = library();
    cfg.reminder_method = "popup".into();
    let mut db = cfg.open().unwrap();
    let id = add(&mut db);
    let key = id.as_str().unwrap();

    run(&db, "task_create", &json!({"id": id, "description": "梳理登录流程"})).unwrap();
    let detail = get(&db, key, false).unwrap();
    let task_id = detail["tasks"][0]["id"].as_str().unwrap().to_owned();

    // Schedule both an item reminder and a task reminder.
    run(
        &db,
        "schedule",
        &json!({"id": id, "due": "2099-01-01T10:00:00Z", "method": "default", "repeat": "none"}),
    )
    .unwrap();
    run(
        &db,
        "task_schedule",
        &json!({"id": task_id, "due": "2099-01-01T09:00:00Z", "method": "popup", "repeat": "daily"}),
    )
    .unwrap();

    let ov = run(&db, "overview", &Value::Null).unwrap();
    assert_eq!(ov["due"], 0);
    assert_eq!(ov["upcoming"], 2);

    let feed = run(&db, "reminders_feed", &Value::Null).unwrap();
    let arr = feed.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["kind"], "task");
    assert_eq!(arr[0]["title"], "梳理登录流程");
    assert_eq!(arr[1]["kind"], "item");

    // Make the task reminder due and verify scan() picks it up.
    db.execute(
        "UPDATE task SET alarm_due='2020-01-01T00:00:00Z' WHERE id=?",
        [&task_id],
    )
    .unwrap();
    let delivery = scan(&db, &cfg).unwrap();
    assert_eq!(delivery.total, 1);
    assert_eq!(delivery.popup, 1);

    let ov2 = run(&db, "overview", &Value::Null).unwrap();
    assert_eq!(ov2["due"], 1);
    assert_eq!(ov2["upcoming"], 1);

    // Completing the task via task_done_alarm finishes the task and clears due count.
    run(
        &db,
        "task_done_alarm",
        &json!({"id": task_id, "finish_task": true}),
    )
    .unwrap();
    let ov3 = run(&db, "overview", &Value::Null).unwrap();
    assert_eq!(ov3["due"], 0);
    assert_eq!(ov3["upcoming"], 1);
    let after = get(&db, key, false).unwrap();
    assert_eq!(after["tasks"][0]["state"], "done");
}

#[test]
fn markdown_attachment_round_trip() {
    let cfg = library();
    let db = cfg.open().unwrap();

    // 1. Standalone .md import extracts heading as title and full text for search
    let md1 = "# 项目方案\n\n包含关键检索词：架构演进。";
    let file1 = cfg.path.join("plan.md");
    fs::write(&file1, md1).unwrap();
    let id = archive::attach(&db, None, &file1).unwrap();
    let id = id.as_str().unwrap();
    let item = get(&db, id, false).unwrap();
    assert_eq!(item["title"], "项目方案");
    assert_eq!(item["assets"][0]["kind"], "markdown");
    assert_eq!(item["assets"][0]["text"], md1);
    assert_eq!(
        list(&db, "all", &json!({"query": "架构演进"})).unwrap()["items"][0]["id"],
        id
    );

    // 2. Attach a second .markdown file to the same item (multiple attachments)
    let md2 = "\u{feff}补充说明：第二份 Markdown 附件。";
    let file2 = cfg.path.join("notes.markdown");
    fs::write(&file2, md2).unwrap();
    archive::attach(&db, Some(id), &file2).unwrap();
    let item = get(&db, id, false).unwrap();
    assert_eq!(item["assets"].as_array().unwrap().len(), 2);
    assert_eq!(
        list(&db, "all", &json!({"query": "第二份"})).unwrap()["items"][0]["id"],
        id
    );

    // 3. Export & import round-trip preserves both markdown attachments
    let dir = archive::export(&db, &cfg.path, Some(id)).unwrap();
    let dir = Path::new(dir.as_str().unwrap());
    let dest = library().open().unwrap();
    assert_eq!(
        archive::import(&dest, dir, Some(&json!({}))).unwrap()[0]["state"],
        "imported"
    );
    let restored = get(&dest, id, false).unwrap();
    assert_eq!(restored["assets"].as_array().unwrap().len(), 2);
    assert_eq!(restored["assets"][0]["kind"], "markdown");
    assert_eq!(restored["assets"][1]["kind"], "markdown");
    assert_eq!(
        archive::asset(&dest, restored["assets"][0]["id"].as_str().unwrap()).unwrap(),
        md1.as_bytes()
    );

    // 4. Binary file disguised as .md is rejected
    let fake_md = cfg.path.join("fake.md");
    fs::write(&fake_md, b"\x00\x01\x02\xffbinary").unwrap();
    assert_eq!(archive::attach(&db, Some(id), &fake_md), Err("UNSUPPORTED"));
}

#[test]
fn projects_aggregation_and_ordering() {
    let cfg = library();
    let mut db = cfg.open().unwrap();

    let a = capture(&mut db, "manual", json!({"request_id": uuid(), "title":"想法A","content":"内容A","type":"想法"}))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = capture(&mut db, "manual", json!({"request_id": uuid(), "title":"问题B","content":"内容B","type":"问题"}))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let c = capture(&mut db, "manual", json!({"request_id": uuid(), "title":"参考C","content":"内容C","type":"参考"}))
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Create project with initial items
    let pid = projects::create_project(
        &db,
        &json!({"name":"游戏设计","description":"核心机制推演","color":"#0ea5e9","item_ids":[a, b]}),
        false,
    )
    .unwrap()["id"]
    .as_str()
    .unwrap()
    .to_owned();

    // Add third item
    projects::add_items(&db, &json!({"project_id": pid, "item_ids": [c]}), false).unwrap();
    let detail = projects::get_project(&db, &pid).unwrap();
    let ids: Vec<&str> = detail["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![a.as_str(), b.as_str(), c.as_str()]);

    // Reorder: move c up
    projects::reorder_item(&db, &json!({"project_id": pid, "item_id": c, "dir": -1})).unwrap();
    let detail2 = projects::get_project(&db, &pid).unwrap();
    let ids2: Vec<&str> = detail2["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids2, vec![a.as_str(), c.as_str(), b.as_str()]);

    // Update project metadata and summary
    projects::update_project(
        &db,
        &json!({"id": pid, "name": "游戏设计 V2", "description": "更新简介", "color": "#6366f1"}),
        false,
    )
    .unwrap();
    projects::save_summary(&db, &pid, "项目综述内容").unwrap();
    let list = projects::list_projects(&db).unwrap();
    assert_eq!(list[0]["name"], "游戏设计 V2");
    assert_eq!(list[0]["summary"], "项目综述内容");
    assert_eq!(list[0]["item_count"], 3);

    // Delete project does NOT delete items
    projects::delete_project(&db, &pid).unwrap();
    assert!(projects::get_project(&db, &pid).is_err());
    assert!(get(&db, &a, false).is_ok());
    assert!(get(&db, &b, false).is_ok());
    assert!(get(&db, &c, false).is_ok());
}
