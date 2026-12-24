//! The database as open files: one JSON file of rows per table, the uploaded and made files as
//! themselves, and readable copies of chats, knowledge and skills. Loading them gives the same rows.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value, json};
use zip::ZipArchive;

use super::content::{Contents, Pack, columns, drop_triggers, tables};
use crate::entry::Entry;
use crate::error::{Error, Result, require};
use crate::exports;
use crate::store::{Config, Store};

const RECORDS: &str = "records/";

/// A file name that is safe on every system.
fn safe(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_. ".contains(c) { c } else { '-' })
        .take(80)
        .collect();
    kept.trim_matches(['-', '.', ' ']).to_string()
}

/// Everything in the scrubbed copy at `db`.
pub fn save(pack: &mut Pack, db: &Path) -> Result<()> {
    let db = Connection::open(db)?;
    let all = tables(&db)?;
    rows(pack, &db, &all.iter().map(String::as_str).collect::<Vec<_>>())?;
    readable(pack, &db)
}

/// The rows of these tables alone, without the readable copies.
pub fn save_only(pack: &mut Pack, db: &Path, only: &[&str]) -> Result<()> {
    rows(pack, &Connection::open(db)?, only)
}

fn rows(pack: &mut Pack, db: &Connection, only: &[&str]) -> Result<()> {
    for &table in only {
        let names = columns(db, table)?;
        let mut statement = db.prepare(&format!("SELECT * FROM \"{table}\""))?;
        let mut rows = statement.query([])?;
        let mut all = Vec::new();
        while let Some(row) = rows.next()? {
            let mut out = Map::new();
            for (at, name) in names.iter().enumerate() {
                let value = match row.get::<_, Sql>(at)? {
                    Sql::Null => Value::Null,
                    Sql::Integer(n) => n.into(),
                    Sql::Real(n) => n.into(),
                    Sql::Text(text) => text.into(),
                    Sql::Blob(bytes) if table == "binaries" => {
                        let id: String = row.get("entry")?;
                        let called = "SELECT coalesce(json_extract(data,'$.name'),'') FROM entries WHERE id=?";
                        let name: String = db.query_row(called, [&id], |r| r.get(0)).unwrap_or_default();
                        let path = format!("originals/{}-{}", safe(&id), safe(&name));
                        pack.add(&path, &bytes)?;
                        json!({ "file": path })
                    }
                    Sql::Blob(bytes) => json!({ "base64": B64.encode(bytes) }),
                };
                out.insert(name.clone(), value);
            }
            all.push(Value::Object(out));
        }
        pack.add(&format!("{RECORDS}{table}.json"), &serde_json::to_vec_pretty(&all)?)?;
    }
    Ok(())
}

fn readable(pack: &mut Pack, db: &Connection) -> Result<()> {
    let sql = "SELECT id,workspace,kind,owner,scope,data,created,updated,version FROM entries \
               WHERE kind IN ('job','knowledge','skill') ORDER BY rowid";
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let data: String = row.get(5)?;
        let item = Entry {
            id: row.get(0)?,
            workspace: row.get(1)?,
            kind: row.get(2)?,
            owner: row.get(3)?,
            scope: row.get(4)?,
            created: row.get(6)?,
            updated: row.get(7)?,
            version: row.get(8)?,
            data: serde_json::from_str(&data)?,
        };
        if let Some(text) = exports::markdown(&item) {
            pack.add(&format!("read/{}/{}/{}.md", safe(&item.workspace), item.kind, safe(&item.id)), text.as_bytes())?;
        }
    }
    Ok(())
}

fn bytes(zip: &mut ZipArchive<File>, path: &str) -> Result<Vec<u8>> {
    let mut content = Vec::new();
    let mut file = zip.by_name(path).map_err(|_| Error::new(422, super::seal::DAMAGED))?;
    file.read_to_end(&mut content).map_err(|_| Error::new(422, super::seal::DAMAGED))?;
    Ok(content)
}

/// Makes a database at `to` with the rows of the archive, in the schema of this version.
pub fn load(zip: &mut ZipArchive<File>, contents: &Contents, to: &Path) -> Result<()> {
    Store::open(to, Arc::new(Config::default()))?.release();
    let db = Connection::open(to)?;
    let known = tables(&db)?;
    let mut saved = BTreeMap::new();
    for listed in &contents.files {
        if let Some(table) = listed.path.strip_prefix(RECORDS).and_then(|name| name.strip_suffix(".json")) {
            let newer = "This was made by a newer version of Mercury. Update Mercury first.";
            require(known.iter().any(|known| known == table), 422, newer)?;
            saved.insert(table.to_string(), listed.path.clone());
        }
    }
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN")?;
    let triggers = drop_triggers(&db)?;
    for table in &known {
        db.execute(&format!("DELETE FROM \"{table}\""), [])?;
    }
    for (table, path) in saved {
        let rows: Vec<Map<String, Value>> = serde_json::from_slice(&bytes(zip, &path)?)?;
        let names = columns(&db, &table)?;
        for row in rows {
            let mut used = Vec::new();
            let mut values = Vec::new();
            for (name, value) in row {
                let newer = "This was made by a newer version of Mercury. Update Mercury first.";
                require(names.contains(&name), 422, newer)?;
                values.push(match value {
                    Value::Null => Sql::Null,
                    Value::Bool(b) => Sql::Integer(b.into()),
                    Value::Number(n) => match n.as_i64() {
                        Some(n) => Sql::Integer(n),
                        None => Sql::Real(n.as_f64().unwrap_or_default()),
                    },
                    Value::String(text) => Sql::Text(text),
                    Value::Object(fields) => {
                        if let Some(file) = fields.get("file").and_then(Value::as_str) {
                            Sql::Blob(bytes(zip, file)?)
                        } else {
                            let text = fields.get("base64").and_then(Value::as_str).unwrap_or_default();
                            Sql::Blob(B64.decode(text).map_err(|_| Error::new(422, super::seal::DAMAGED))?)
                        }
                    }
                    Value::Array(_) => return Err(Error::new(422, super::seal::DAMAGED)),
                });
                used.push(format!("\"{name}\""));
            }
            let marks = vec!["?"; used.len()].join(",");
            let sql = format!("INSERT INTO \"{table}\"({}) VALUES({marks})", used.join(","));
            db.prepare_cached(&sql)?.execute(params_from_iter(values))?;
        }
    }
    for trigger in triggers {
        db.execute_batch(&trigger)?;
    }
    let loose = db.prepare("PRAGMA foreign_key_check")?.exists([])?;
    require(!loose, 422, "The records in this file do not fit together, so nothing was taken from it.")?;
    db.execute_batch("COMMIT")?;
    Ok(())
}
