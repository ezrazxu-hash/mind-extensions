use super::*;
use serde_json::json;

fn edit(s: &Settings, id: &str, text: &str) {
    let db = s.open().unwrap();
    let rev = crate::get(&db, id, false).unwrap()["revision"].clone();
    crate::change(
        &db,
        &json!({"id":id,"revision":rev,"action":"edit","title":"测试","content":text}),
    )
    .unwrap();
}
fn purge(s: &Settings, id: &str) {
    let db = s.open().unwrap();
    for action in ["trash", "purge"] {
        let rev = crate::get(&db, id, action == "purge").unwrap()["revision"].clone();
        crate::change(&db, &json!({"id":id,"revision":rev,"action":action})).unwrap();
    }
}
fn apply(
    s: &Settings,
    cfg: &BackupConfig,
    p: &MergePlan,
    id: &str,
    choice: ConflictChoice,
    push: bool,
) -> MergeApplyResult {
    apply_reviewed_merge(
        s,
        cfg,
        None,
        HashMap::from([(id.to_string(), choice)]),
        push,
        Some((&p.target_id, p.local_rev)),
    )
    .unwrap()
}

#[test]
fn historical_merge_reviews_clean_rows_without_rewinding_sync() {
    let (dir, a, b, cfg, id) = paired_libraries();
    let old = analyze_merge(&b, &cfg, None).unwrap().target_id;
    edit(&a, &id, "当前正文");
    run_backup(&a, &cfg, true, None).unwrap();
    let latest = pull_latest(&b, &cfg).unwrap().head_id;
    assert_ne!(old, latest);
    let p = analyze_merge(&b, &cfg, Some(&old)).unwrap();
    assert_eq!(p.conflicts.len(), 1);
    let result = apply_reviewed_merge(
        &b,
        &cfg,
        Some(&old),
        HashMap::from([(id.clone(), ConflictChoice::KeepRemote)]),
        false,
        Some((&old, p.local_rev)),
    )
    .unwrap();
    assert_eq!(result.head_id, latest);
    assert_eq!(
        crate::get(&b.open().unwrap(), &id, false).unwrap()["content"],
        "原文"
    );
    assert!(matches!(
        run_backup(&b, &cfg, true, None).unwrap(),
        BackupOutcome::Saved(_)
    ));
    pull_latest(&a, &cfg).unwrap();
    assert_eq!(
        crate::get(&a.open().unwrap(), &id, false).unwrap()["content"],
        "原文"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn revived_item_keeps_replayable_history() {
    for full in [false, true] {
        let (dir, a, b, cfg, id) = paired_libraries();
        edit(&a, &id, "可恢复的正文需要一个完整的起始版本");
        run_backup(&a, &cfg, true, None).unwrap();
        pull_latest(&b, &cfg).unwrap();
        purge(&a, &id);
        let value = "可恢复的正文需要一个完整的起始版本！";
        edit(&b, &id, value);
        run_backup_ex(&a, &cfg, true, None, full).unwrap();
        let p = analyze_merge(&b, &cfg, None).unwrap();
        assert!(p.conflicts[0].remote_deleted);
        let r = apply(&b, &cfg, &p, &id, ConflictChoice::KeepLocal, true);
        assert!(r.pushed, "{r:?}");
        pull_latest(&a, &cfg).unwrap();
        verify_latest(&a, &cfg).unwrap();
        assert_eq!(
            crate::get(&a.open().unwrap(), &id, false).unwrap()["content"],
            value
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
#[test]
fn purged_here_edited_there_requires_choice() {
    for full in [false, true] {
        for keep in [true, false] {
            let (dir, a, b, cfg, id) = paired_libraries();
            purge(&b, &id);
            edit(&a, &id, "云端新正文");
            run_backup_ex(&a, &cfg, true, None, full).unwrap();
            let p = analyze_merge(&b, &cfg, None).unwrap();
            assert!(p.conflicts[0].local_deleted);
            let r = apply(
                &b,
                &cfg,
                &p,
                &id,
                if keep {
                    ConflictChoice::KeepLocal
                } else {
                    ConflictChoice::KeepRemote
                },
                true,
            );
            assert!(r.pushed, "{r:?}");
            pull_latest(&a, &cfg).unwrap();
            for s in [&a, &b] {
                let db = s.open().unwrap();
                assert_eq!(crate::get(&db, &id, false).is_err(), keep);
                let count: i64 = db
                    .query_row("SELECT count(*) FROM task WHERE item_id=?", [&id], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(count, if keep { 0 } else { 1 });
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
#[test]
fn reviewed_merge_preserves_revision_and_deferred_base() {
    for full in [false, true] {
        let (dir, a, b, cfg, id) = paired_libraries();
        edit(&a, &id, "a\nb\nc");
        run_backup(&a, &cfg, true, None).unwrap();
        pull_latest(&b, &cfg).unwrap();
        edit(&a, &id, "A\nb\nc");
        edit(&b, &id, "a\nb\nD");
        edit(&b, &id, "a\nb\nC");
        let stale = crate::get(&b.open().unwrap(), &id, false).unwrap()["revision"].clone();
        run_backup_ex(&a, &cfg, true, None, full).unwrap();
        let p = analyze_merge(&b, &cfg, None).unwrap();
        for choices in [
            HashMap::new(),
            HashMap::from([
                (id.clone(), ConflictChoice::KeepLocal),
                ("extra".into(), ConflictChoice::KeepBoth),
            ]),
        ] {
            assert!(apply_reviewed_merge(
                &b,
                &cfg,
                None,
                choices,
                false,
                Some((&p.target_id, p.local_rev))
            )
            .is_err());
        }
        let result = apply(
            &b,
            &cfg,
            &p,
            &id,
            ConflictChoice::Text(Default::default()),
            false,
        );
        assert_eq!(result.updated_items, 1);
        assert_eq!(
            crate::change(
                &b.open().unwrap(),
                &json!({"action":"edit","id":id,"revision":stale,"content":"过时"})
            ),
            Err("REVISION_CONFLICT")
        );
        edit(&a, &id, "A\nB\nc");
        run_backup_ex(&a, &cfg, true, None, full).unwrap();
        let p = analyze_merge(&b, &cfg, None).unwrap();
        assert!(p.conflicts[0].text_plan.is_some());
        let result = apply(
            &b,
            &cfg,
            &p,
            &id,
            ConflictChoice::Text(Default::default()),
            false,
        );
        assert_eq!(result.updated_items, 1);
        assert_eq!(
            crate::get(&b.open().unwrap(), &id, false).unwrap()["content"],
            "A\nB\nC"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
#[test]
fn compacted_pull_retains_history_and_bad_snapshot_is_rejected() {
    let (dir, a, b, cfg, id) = paired_libraries();
    edit(&a, &id, "快照中的历史正文");
    edit(&a, &id, "快照中的历史正文2");
    run_backup_ex(&a, &cfg, true, None, true).unwrap();
    pull_latest(&b, &cfg).unwrap();
    let h = crate::versions::history(&b.open().unwrap(), &id, i64::MAX).unwrap();
    assert!(h.as_array().unwrap().len() >= 3);
    edit(&a, &id, "快照中的历史正文3");
    run_backup(&a, &cfg, true, None).unwrap();
    pull_latest(&b, &cfg).unwrap();
    a.open()
        .unwrap()
        .execute("UPDATE text_version SET bytes=x'00' WHERE seq=1", [])
        .unwrap();
    assert!(run_backup_ex(&a, &cfg, true, None, true).is_err());
    verify_latest(&b, &cfg).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compacted_status_change_invalidates_old_revision() {
    let (dir, a, b, cfg, id) = paired_libraries();
    b.open()
        .unwrap()
        .execute("UPDATE item SET revision=10 WHERE id=?", [&id])
        .unwrap();
    run_backup(&b, &cfg, true, None).unwrap();
    pull_latest(&a, &cfg).unwrap();
    a.open()
        .unwrap()
        .execute(
            "UPDATE item SET status='archived', revision=8 WHERE id=?",
            [&id],
        )
        .unwrap();
    run_backup_ex(&a, &cfg, true, None, true).unwrap();
    pull_latest(&b, &cfg).unwrap();
    let item = crate::get(&b.open().unwrap(), &id, false).unwrap();
    assert!(item["revision"].as_i64().unwrap() > 10);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unrelated_delta_preserves_local_purge() {
    let (dir, a, b, cfg, id) = paired_libraries();
    purge(&b, &id);
    crate::capture(
        &mut a.open().unwrap(),
        "manual",
        json!({"request_id":"new","content":"另一条"}),
    )
    .unwrap();
    run_backup(&a, &cfg, true, None).unwrap();
    let p = analyze_merge(&b, &cfg, None).unwrap();
    assert!(p.conflicts.is_empty(), "{p:?}");
    let r = apply_reviewed_merge(
        &b,
        &cfg,
        None,
        HashMap::new(),
        true,
        Some((&p.target_id, p.local_rev)),
    )
    .unwrap();
    assert!(r.pushed);
    pull_latest(&a, &cfg).unwrap();
    for s in [&a, &b] {
        let db = s.open().unwrap();
        assert!(crate::get(&db, &id, false).is_err());
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM item WHERE body->>'$.content'='另一条'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snapshot_history_uid_collision_rolls_back() {
    let (dir, a, b, cfg, id) = paired_libraries();
    edit(&a, &id, "云端历史");
    edit(&b, &id, "本地历史");
    let uid: String = b
        .open()
        .unwrap()
        .query_row(
            "SELECT uid FROM text_version ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    a.open()
        .unwrap()
        .execute(
            "UPDATE text_version SET uid=? WHERE seq=(SELECT max(seq) FROM text_version)",
            [uid],
        )
        .unwrap();
    run_backup_ex(&a, &cfg, true, None, true).unwrap();
    let p = analyze_merge(&b, &cfg, None).unwrap();
    let err = apply_reviewed_merge(
        &b,
        &cfg,
        None,
        HashMap::from([(id.clone(), ConflictChoice::KeepRemote)]),
        false,
        Some((&p.target_id, p.local_rev)),
    )
    .unwrap_err();
    assert!(err.contains("历史版本标识冲突"), "{err}");
    assert_eq!(
        crate::get(&b.open().unwrap(), &id, false).unwrap()["content"],
        "本地历史"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn accepted_purge_counts_as_one_update() {
    for full in [false, true] {
        let (dir, a, b, cfg, id) = paired_libraries();
        edit(&b, &id, "本地编辑");
        purge(&a, &id);
        run_backup_ex(&a, &cfg, true, None, full).unwrap();
        let p = analyze_merge(&b, &cfg, None).unwrap();
        let r = apply(&b, &cfg, &p, &id, ConflictChoice::KeepRemote, false);
        assert_eq!(r.updated_items, 1);
        assert!(crate::get(&b.open().unwrap(), &id, false).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn compare_latest_previews_both_sides_without_applying() {
    let (dir, a, b, cfg, id) = paired_libraries();
    let clean = compare_latest(&b, &cfg).unwrap();
    assert_eq!(clean["dirty"], false);
    assert!(clean["plan"].is_null());
    edit(&a, &id, "云端修订");
    let local = compare_latest(&a, &cfg).unwrap();
    assert_eq!(local["local"][0]["preview"], "云端修订");
    assert!(local["local"][0]["fields"].as_array().unwrap().iter()
        .any(|f| f[1] == "原文" && f[2] == "云端修订"));
    run_backup(&a, &cfg, true, None).unwrap();
    let diff = compare_latest(&b, &cfg).unwrap();
    assert_eq!(diff["plan"]["changes"][0]["kind"], "云端更新");
    assert!(diff["plan"]["changes"][0]["fields"].as_array().unwrap().iter()
        .any(|f| f[1] == "原文" && f[2] == "云端修订"));
    assert_eq!(crate::get(&b.open().unwrap(), &id, false).unwrap()["content"], "原文");
    edit(&b, &id, "本地修订");
    let conflict = compare_latest(&b, &cfg).unwrap();
    assert_eq!(conflict["plan"]["conflicts"][0]["id"], id);
    assert_eq!(conflict["local"][0]["preview"], "本地修订");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn offline_journals_are_reviewed_and_keep_both_has_one_append_target() {
    let (dir,a,b,cfg,_) = paired_libraries();
    let save = |s:&Settings, text:&str| {
        crate::quick_save(&mut s.open().unwrap(), json!({"type":"日记","request_id":text,"content":text}),None,false)
            .unwrap()["id"].as_str().unwrap().to_owned()
    };
    let id = save(&a,"甲设备");
    assert_eq!(id,save(&b,"乙设备"));
    run_backup(&a,&cfg,true,None).unwrap();
    let p=analyze_merge(&b,&cfg,None).unwrap();
    assert!(p.conflicts.iter().any(|c|c.id==id));
    let r=apply(&b,&cfg,&p,&id,ConflictChoice::KeepBoth,true);
    assert_eq!(r.conflict_copies,1);
    assert_eq!(save(&b,"继续"),id);
    let db=b.open().unwrap();
    let n:i64=db.query_row("SELECT count(*) FROM item WHERE body->>'$.journal_day' IS NOT NULL",[],|r|r.get(0)).unwrap();
    assert_eq!(n,1);
    assert!(crate::get(&db,&id,false).unwrap()["content"].as_str().unwrap().contains("甲设备"));
    drop(db);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_preview_includes_metadata_and_related_changes() {
    let (dir,a,_,cfg,id)=paired_libraries();
    let db=a.open().unwrap();
    db.execute("UPDATE item SET stage='organized',status='archived' WHERE id=?",[&id]).unwrap();
    crate::organize::set_tags(&db,&id,&json!(["工作"])).unwrap();
    let diff=compare_latest(&a,&cfg).unwrap();
    let fields=diff["local"][0]["fields"].as_array().unwrap();
    assert!(fields.contains(&json!(["状态","inbox","archived"])));
    assert!(fields.contains(&json!(["阶段","inbox","organized"])));
    assert!(fields.iter().any(|f|f[2]=="标签有变化"));
    drop(db);
    fs::remove_dir_all(dir).unwrap();
}
