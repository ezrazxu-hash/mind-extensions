use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
type Res<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// Optional sync tables can appear after a library has already been opened.
pub(crate) fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let state = if db.table_exists(Some("main"), "text_schema")? {
        Some(
            db.query_row("SELECT version,tracked FROM main.text_schema", [], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?,
        )
    } else {
        None
    };
    if state.is_some_and(|(v, _)| v != 1) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    if state == Some((1, 2)) {
        return Ok(());
    }
    let tracked=db.table_exists(Some("main"),"_sync_changelog")? && db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('_backup_state') WHERE name='remote_fp')",[],|r|r.get::<_,bool>(0))?;
    if state.is_some() && !tracked {
        return Ok(());
    }
    let run = || -> rusqlite::Result<()> {
        if state.is_none() {
            db.execute_batch(include_str!("text_versions.sql"))?;
        }
        if tracked {
            if db.table_exists(None, "text_base")? && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('text_base') WHERE name='metadata')",
                [], |r| r.get::<_,bool>(0))? {
                db.execute_batch("ALTER TABLE text_base ADD COLUMN metadata TEXT")?;
            }
            db.execute_batch(include_str!("text_tracking.sql"))?;
        }
        Ok(())
    };
    if db.is_autocommit() {
        let tx = db.unchecked_transaction()?;
        run()?;
        tx.commit()
    } else {
        run()
    }
}

fn zip(raw: &[u8]) -> Res<Vec<u8>> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    z.write_all(raw).map_err(err)?;
    z.finish().map_err(err)
}
fn digest(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct Entry {
    uid: String,
    item: String,
    at: String,
    device: String,
    parent: Option<String>,
    depth: usize,
    prefix: usize,
    suffix: usize,
    bytes: String,
    hash: String,
}
const FIELDS: &str = "uid,item,at,device,parent,depth,prefix,suffix,bytes,hash";
fn entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        uid: r.get(0)?,
        item: r.get(1)?,
        at: r.get(2)?,
        device: r.get(3)?,
        parent: r.get(4)?,
        depth: r.get(5)?,
        prefix: r.get(6)?,
        suffix: r.get(7)?,
        bytes: STANDARD.encode(r.get::<_, Vec<u8>>(8)?),
        hash: r.get(9)?,
    })
}
type Raw = std::rc::Rc<Vec<u8>>;
#[derive(Default)]
struct Decoder {
    cache: std::collections::HashMap<String, (String, usize, Raw)>,
    size: usize,
}
impl Decoder {
    fn decode(&mut self, db: &Connection, v: &Entry) -> Res<Raw> {
        if v.depth > 30 {
            return Err("版本链过长".into());
        }
        let old = if let Some(id) = &v.parent {
            if let Some((item, depth, raw)) = self.cache.get(id) {
                if item != &v.item || depth.checked_add(1) != Some(v.depth) {
                    return Err("历史父版本不匹配".into());
                }
                raw.clone()
            } else {
                let p = db
                    .query_row(
                        &format!("SELECT {FIELDS} FROM text_version WHERE uid=? AND item=?"),
                        params![id, v.item],
                        entry,
                    )
                    .map_err(|_| "缺少历史父版本")?;
                if p.depth.checked_add(1) != Some(v.depth) {
                    return Err("历史版本链不完整".into());
                }
                self.decode(db, &p)?
            }
        } else {
            if v.depth != 0 {
                return Err("快照缺失".into());
            }
            Raw::default()
        };
        if v.prefix > old.len() || v.suffix > old.len() - v.prefix {
            return Err("历史差异越界".into());
        }
        let z = STANDARD.decode(&v.bytes).map_err(err)?;
        let mut raw = old[..v.prefix].to_vec();
        let limit = (64 * 1024 * 1024usize)
            .checked_sub(v.prefix + v.suffix)
            .ok_or("历史版本过大")?;
        let mut dec = ZlibDecoder::new(&z[..]);
        (&mut dec)
            .take(limit as u64 + 1)
            .read_to_end(&mut raw)
            .map_err(err)?;
        if raw.len() - v.prefix > limit || dec.total_in() != z.len() as u64 {
            return Err("历史压缩数据异常".into());
        }
        raw.extend_from_slice(&old[old.len() - v.suffix..]);
        if digest(&raw) != v.hash {
            return Err("历史版本校验失败".into());
        }
        let raw = Raw::new(raw);
        if self.size + raw.len() > 32 * 1024 * 1024 || self.cache.len() >= 1024 {
            self.cache.clear();
            self.size = 0
        }
        self.size += raw.len();
        self.cache
            .insert(v.uid.clone(), (v.item.clone(), v.depth, raw.clone()));
        Ok(raw)
    }
    fn read(&mut self, db: &Connection, v: &Entry) -> Res<Raw> {
        if let Some((_, _, raw)) = self.cache.get(&v.uid) {
            return Ok(raw.clone());
        }
        self.decode(db, v)
    }
}
fn unpack(db: &Connection, v: &Entry) -> Res<Raw> {
    Decoder::default().decode(db, v)
}

pub(crate) fn verify(db: &Connection) -> Res<()> {
    if !db.table_exists(Some("main"), "text_version").map_err(err)? {
        return Ok(());
    }
    let mut stmt = db
        .prepare(&format!(
            "SELECT {FIELDS} FROM main.text_version ORDER BY item,seq"
        ))
        .map_err(err)?;
    let mut decoder = Decoder::default();
    for v in stmt.query_map([], entry).map_err(err)? {
        let v = v.map_err(err)?;
        let raw = decoder
            .decode(db, &v)
            .map_err(|e| format!("历史版本 {} 校验失败：{e}", v.uid))?;
        let parsed: Value = serde_json::from_slice(&raw).map_err(err)?;
        if !parsed.is_object() {
            return Err("历史正文格式错误".into());
        }
    }
    Ok(())
}

fn insert(db: &Connection, v: &Entry, pending: bool) -> Res<()> {
    db.execute(&format!("INSERT INTO text_version({FIELDS},pending) VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(uid) DO NOTHING"),params![v.uid,v.item,v.at,v.device,v.parent,v.depth,v.prefix,v.suffix,STANDARD.decode(&v.bytes).map_err(err)?,v.hash,pending]).map_err(err)?;
    Ok(())
}
#[cfg(test)]
fn record(db: &Connection, id: &str, at: &str, body: &str, device: &str) -> Res<()> {
    append(db, id, at, body, device, false)
}
pub(crate) fn remember_once(
    db: &Connection,
    id: &str,
    at: &str,
    body: &str,
    device: &str,
) -> Res<()> {
    append(db, id, at, body, device, true)
}
fn append(db: &Connection, id: &str, at: &str, body: &str, device: &str, replay: bool) -> Res<()> {
    let val: Value = serde_json::from_str(body).map_err(err)?;
    let raw = serde_json::to_vec(
        &json!({"title":val["title"],"content":val["content"],"note":val["note"]}),
    )
    .map_err(err)?;
    let hash = digest(&raw);
    if replay
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM text_version WHERE item=? AND hash=?)",
                params![id, hash],
                |r| r.get::<_, bool>(0),
            )
            .map_err(err)?
    {
        return Ok(());
    }
    let prev = db
        .query_row(
            &format!("SELECT {FIELDS} FROM text_version WHERE item=? ORDER BY seq DESC LIMIT 1"),
            [id],
            entry,
        )
        .optional()
        .map_err(err)?;
    let mut v = Entry {
        uid: crate::uuid(),
        item: id.into(),
        at: at.into(),
        device: device.into(),
        parent: None,
        depth: 0,
        prefix: 0,
        suffix: 0,
        bytes: String::new(),
        hash,
    };
    if raw.len() > 64 * 1024 * 1024 {
        return Err("历史版本过大".into());
    }
    let mut packed = zip(&raw)?;
    if let Some(p) = prev {
        if p.hash == v.hash {
            return Ok(());
        }
        if p.depth < 30 {
            let old = unpack(db, &p)?;
            let n = old.iter().zip(&raw).take_while(|(a, b)| a == b).count();
            let m = old[n..]
                .iter()
                .rev()
                .zip(raw[n..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let patch = zip(&raw[n..raw.len() - m])?;
            if patch.len() < packed.len() {
                v.parent = Some(p.uid);
                v.depth = p.depth + 1;
                v.prefix = n;
                v.suffix = m;
                packed = patch;
            }
        }
    }
    v.bytes = STANDARD.encode(packed);
    insert(db, &v, true)
}
// Caller holds a transaction, so a failed compression never consumes the queue.
pub(crate) fn flush(db: &Connection) -> Res<()> {
    consume(db, false)
}
pub(crate) fn replayed(db: &Connection) -> Res<()> {
    consume(db, true)
}
fn consume(db: &Connection, replay: bool) -> Res<()> {
    let mut stmt = db
        .prepare("SELECT item,at,body FROM version_queue ORDER BY seq")
        .map_err(err)?;
    let mut rows = stmt.query([]).map_err(err)?;
    let device = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "本机".into());
    while let Some(r) = rows.next().map_err(err)? {
        append(
            db,
            &r.get::<_, String>(0).map_err(err)?,
            &r.get::<_, String>(1).map_err(err)?,
            &r.get::<_, String>(2).map_err(err)?,
            &device,
            replay,
        )?;
    }
    db.execute("DELETE FROM version_queue", []).map_err(err)?;
    Ok(())
}
pub(crate) fn drain(db: &Connection) -> Res<()> {
    let tx = db.unchecked_transaction().map_err(err)?;
    flush(&tx)?;
    tx.commit().map_err(err)
}
pub(crate) fn outgoing(db: &Connection) -> Res<(i64, Vec<Entry>)> {
    let mut st = db
        .prepare(&format!(
            "SELECT {FIELDS},seq FROM text_version WHERE pending=1 ORDER BY seq"
        ))
        .map_err(err)?;
    let mut rows = st.query([]).map_err(err)?;
    let mut end = 0;
    let mut decoder = Decoder::default();
    let mut list = vec![];
    while let Some(r) = rows.next().map_err(err)? {
        end = r.get(10).map_err(err)?;
        let v = entry(r).map_err(err)?;
        decoder.decode(db, &v)?;
        list.push(v);
    }
    Ok((end, list))
}
pub(crate) fn receive_snapshot(db: &Connection) -> Res<()> {
    let mut stmt = db
        .prepare(&format!(
            "SELECT {FIELDS} FROM remote.text_version ORDER BY seq"
        ))
        .map_err(err)?;
    let mut rows = stmt.query([]).map_err(err)?;
    let mut decoder = Decoder::default();
    while let Some(row) = rows.next().map_err(err)? {
        receive_entry(db, &entry(row).map_err(err)?, &mut decoder)?;
    }
    Ok(())
}

pub(crate) fn receive(db: &Connection, list: &[Entry]) -> Res<()> {
    let mut decoder = Decoder::default();
    for v in list {
        receive_entry(db, v, &mut decoder)?;
    }
    Ok(())
}

fn receive_entry(db: &Connection, v: &Entry, decoder: &mut Decoder) -> Res<()> {
    insert(db, v, false)?;
    let stored = db
        .query_row(
            &format!("SELECT {FIELDS} FROM text_version WHERE uid=?"),
            [&v.uid],
            entry,
        )
        .map_err(err)?;
    if stored.item != v.item || stored.hash != v.hash {
        return Err("历史版本标识冲突".into());
    }
    decoder.decode(db, &stored)?;
    Ok(())
}
pub fn history(db: &Connection, id: &str, before: i64) -> crate::Result<Value> {
    let tx = db.unchecked_transaction().map_err(crate::db_error)?;
    flush(&tx).map_err(|_| "HISTORY_CORRUPT")?;
    let mut list = vec![];
    let mut decoder = Decoder::default();
    {
        let mut st=tx.prepare(&format!("SELECT {FIELDS},seq FROM text_version WHERE item=? AND seq<? ORDER BY seq DESC LIMIT 31")).map_err(crate::db_error)?;
        let mut rows = st.query(params![id, before]).map_err(crate::db_error)?;
        while let Some(r) = rows.next().map_err(crate::db_error)? {
            let v = entry(r).map_err(crate::db_error)?;
            let mut body: Value =
                serde_json::from_slice(&decoder.read(&tx, &v).map_err(|_| "HISTORY_CORRUPT")?)
                    .map_err(|_| "HISTORY_CORRUPT")?;
            body["at"] = json!(v.at);
            body["device"] = json!(v.device);
            body["seq"] = json!(r.get::<_, i64>(10).map_err(crate::db_error)?);
            list.push(body)
        }
    }
    tx.commit().map_err(crate::db_error)?;
    Ok(json!(list))
}

pub fn history_page(db: &Connection, data: &Value) -> crate::Result<Value> {
    let id = data["id"].as_str().ok_or(crate::INVALID)?;
    let mut page = history(db, id, data["before"].as_i64().unwrap_or(i64::MAX))?;
    let field = data["field"].as_str().unwrap_or("content");
    if !matches!(field, "title" | "content" | "note") {
        return Err(crate::INVALID);
    }
    if let Some(current) = data["source"].as_str() {
        for row in page.as_array_mut().ok_or(crate::INVALID)? {
            row["mapping"] = json!(crate::text_merge::map_history(
                current,
                row[field].as_str().unwrap_or(""),
                data["paragraph"] == true
            ));
        }
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_chain_has_checkpoints_and_rejects_corruption() {
        let db = crate::library::init_memory_db();
        migrate(&db).unwrap();
        let mut expected = vec![];
        for i in 0..65 {
            let content = format!(
                "{}第 {i} 次修订🙂\n{}",
                "上文".repeat(800),
                "下文".repeat(800)
            );
            record(
                &db,
                "a",
                "2026-12-26",
                &json!({"content":content}).to_string(),
                "本地",
            )
            .unwrap();
            expected.push(content);
        }
        let (_, list) = outgoing(&db).unwrap();
        assert_eq!(list.len(), 65);
        assert_eq!(list.iter().filter(|v| v.parent.is_none()).count(), 3);
        let mut decoder = Decoder::default();
        let tip = decoder.read(&db, &list[30]).unwrap();
        assert_eq!(decoder.cache.len(), 31);
        assert!(std::rc::Rc::ptr_eq(
            &tip,
            &decoder.read(&db, &list[30]).unwrap()
        ));
        for (v, content) in list.iter().zip(expected) {
            let restored: Value = serde_json::from_slice(&unpack(&db, v).unwrap()).unwrap();
            assert_eq!(restored["content"], content);
        }
        let mut bad = list[2].clone();
        bad.prefix = usize::MAX;
        assert!(unpack(&db, &bad).is_err());
        assert_eq!(
            history(&db, "a", i64::MAX)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            31
        );
    }
}
