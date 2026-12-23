//! Reads the pages of subscribed websites one at a time. A transaction saves the text and moves the
//! cursor together.

use std::sync::Arc;

use rusqlite::{Connection, params};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::error::{Error, Result, allow, valid};
use crate::module::{Errand, Memory};
use crate::site_policy::{self, Rules};
use crate::sites::{self, Pin};
use crate::web::{self, Page};
use crate::{Config, Ctx, Entry, Module, Store};

/// One read of one website. Without a pin it reads the access rules.
#[derive(Clone)]
struct Read {
    workspace: String,
    actor: String,
    site: String,
    version: i64,
    origin: String,
    address: String,
    pin: Option<Pin>,
}

fn current<'a>(db: &'a Connection, config: &'a Arc<Config>, task: &Read) -> Result<(Ctx<'a>, Entry)> {
    let ctx = Ctx::new(db, &task.workspace, &task.actor, config)?;
    let record = ctx.own_at(&task.site, "website", task.version)?;
    allow(sites::authorize(&ctx, &record)? == task.origin && sites::is_active(&record))?;
    Ok((ctx, record))
}

/// Access and control are checked again before any request leaves.
async fn fetch(store: Arc<Store>, task: Read) -> Result<Value> {
    store.read(|db| {
        let (ctx, record) = current(db, &store.config, &task)?;
        if let Some(pin) = &task.pin {
            allow(sites::inspect_page(&ctx, &record, &task.address)? == Ok(pin.clone()))?;
        }
        Ok(())
    })?;
    let outcome = web::outcome_before(&store.config, &task.address);
    let act = Act { kind: "web read", destination: &task.address, outcome, ..Act::default() };
    store.write(|db| actions::append(db, &task.actor, &act))?;
    Ok(match task.pin {
        None => serde_json::to_value(site_policy::read(&store.config, &task.address).await?)?,
        Some(_) => serde_json::to_value(web::fetch(&store.config, &task.address).await?)?,
    })
}

fn rules(memory: &Memory, site: &str, pass: &str) -> Option<Rules> {
    let kept = memory.get(&format!("rules/{site}"))?;
    let same = kept["pass"] == pass;
    same.then(|| serde_json::from_value(kept["rules"].clone()).ok()).flatten()
}

/// The next website page that is due, after settling every one that needs no request.
fn select(db: &Connection, config: &Arc<Config>, stamp: i64, memory: &mut Memory) -> Result<Option<Read>> {
    let rows = db
        .prepare_cached(
            "SELECT e.id,e.owner,e.workspace FROM entries e JOIN members m ON e.workspace=m.workspace AND \
             e.owner=m.address WHERE e.kind='website' AND ((json_extract(e.data,'$.status') IN ('reading','queued') \
             AND json_extract(e.data,'$.nextRead')<=?1) OR json_extract(e.data,'$.due') BETWEEN 1 AND ?1) \
             ORDER BY e.updated,e.rowid",
        )?
        .query_map(params![stamp], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, owner, workspace) in rows {
        let ctx = Ctx::new(db, &workspace, &owner, config)?;
        let Some(mut record) = ctx.load(&id)? else { continue };
        if !ctx.visible(&record)? {
            continue;
        }
        let origin = match sites::authorize(&ctx, &record) {
            Ok(origin) => origin,
            Err(error) if error.status == 500 => return Err(error),
            Err(_) => {
                sites::cancel(&mut record, "The site or its audience is no longer available.");
                ctx.save(&mut record)?;
                continue;
            }
        };
        if memory.get(&format!("next/{origin}")).and_then(Value::as_i64).is_some_and(|next| stamp < next) {
            continue;
        }
        if record.has("due") {
            sites::begin(&mut record, stamp);
            ctx.save(&mut record)?;
        }
        let Some(address) = record.strings("todo").into_iter().next() else { continue };
        let pin = match sites::inspect_page(&ctx, &record, &address) {
            Ok(pin) => pin,
            Err(error) if error.status == 500 => return Err(error),
            Err(_) => {
                sites::cancel(&mut record, "The saved pages no longer have the same audience.");
                ctx.save(&mut record)?;
                continue;
            }
        };
        let pin = match pin {
            Ok(pin) => pin,
            Err(skip) => {
                sites::record_result(&ctx, &mut record, stamp, skip, "", 0)?;
                return Ok(None);
            }
        };
        if !site_policy::public_link(&origin, &address) {
            sites::record_result(&ctx, &mut record, stamp, "Excluded", "", 0)?;
            return Ok(None);
        }
        let known = rules(memory, &record.id, record.text("passId"));
        if known.as_ref().is_some_and(|rules| !rules.accepts(&address)) {
            sites::record_result(&ctx, &mut record, stamp, "Restricted by website", "", 0)?;
            return Ok(None);
        }
        if record.text("status") == "queued" {
            record.set("status", "reading");
            ctx.save(&mut record)?;
        }
        return Ok(Some(Read {
            workspace: ctx.wid,
            actor: ctx.actor,
            site: record.id,
            version: record.version,
            origin,
            address,
            pin: known.map(|_| pin),
        }));
    }
    Ok(None)
}

fn save(
    db: &Connection,
    config: &Arc<Config>,
    task: &Read,
    result: Result<Value>,
    stamp: i64,
    memory: &mut Memory,
) -> Result<()> {
    let key = format!("rules/{}", task.site);
    // The request was made, so the site's delay counts even when the reply is no longer wanted.
    let wait = match &task.pin {
        None => result.as_ref().ok().and_then(|read| read["delay"].as_i64()),
        Some(_) => memory.get(&key).and_then(|kept| kept["rules"]["delay"].as_i64()),
    };
    let wait = wait.unwrap_or(1000);
    memory.insert(format!("next/{}", task.origin), (stamp + wait).into());
    let (ctx, mut record) = current(db, config, task)?;
    let pass = record.text("passId").to_string();
    let Some(pin) = &task.pin else {
        match result.and_then(|value| Ok(serde_json::from_value::<Rules>(value)?)) {
            Ok(read) => {
                record.set("nextRead", stamp + read.delay);
                memory.insert(key, json!({"pass": pass, "rules": read}));
            }
            Err(error) => {
                sites::end(&mut record, stamp, &error.message);
            }
        }
        return ctx.save(&mut record);
    };
    let delay = rules(memory, &task.site, &pass).ok_or_else(|| Error::new(409, "The rules changed."))?.delay;
    if sites::inspect_page(&ctx, &record, &task.address)? != Ok(pin.clone()) {
        return sites::record_result(&ctx, &mut record, stamp, "Changed during read", "", 0);
    }
    let (mut outcome, mut error) = ("Failed", String::new());
    match result.and_then(|value| Ok(serde_json::from_value::<Page>(value)?)) {
        Ok(page) => {
            db.execute_batch("SAVEPOINT page")?;
            let saved = valid(task.address == page.url, "The page address changed.")
                .and_then(|()| sites::save_page(&ctx, &record, pin, &page, stamp));
            match saved {
                Ok(saved) => {
                    outcome = saved;
                    if page.indexable {
                        sites::discover(&mut record, &task.origin, &page);
                    }
                }
                // Reported and passed over. A page that can never be saved is not asked for for ever.
                Err(failure) => {
                    db.execute_batch("ROLLBACK TO page")?;
                    error = failure.message;
                }
            }
            db.execute_batch("RELEASE page")?;
        }
        Err(failure) => error = failure.message,
    }
    sites::record_result(&ctx, &mut record, stamp, outcome, &error, delay)
}

fn errand(store: &Arc<Store>, db: &Connection, stamp: i64, memory: &mut Memory) -> Result<Option<Errand>> {
    let Some(task) = select(db, &store.config, stamp, memory)? else { return Ok(None) };
    let work = Box::pin(fetch(store.clone(), task.clone()));
    Ok(Some(Errand {
        work,
        done: Box::new(move |db, config, stamp, memory, result| {
            // A changed subscription, role or audience discards a late reply.
            db.execute_batch("SAVEPOINT reply")?;
            if let Err(error) = save(db, config, &task, result, stamp, memory) {
                db.execute_batch("ROLLBACK TO reply")?;
                memory.remove(&format!("rules/{}", task.site));
                if error.status == 500 {
                    db.execute_batch("RELEASE reply")?;
                    return Err(error);
                }
            }
            db.execute_batch("RELEASE reply")?;
            Ok(())
        }),
    }))
}

pub static MODULE: Module = Module { name: "site_reader", errand: Some(errand), ..Module::NONE };
