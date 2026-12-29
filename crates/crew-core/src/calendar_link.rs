//! A read-only calendar address with a secret part. Only the digest of the secret is kept.

use ring::digest::{SHA256, digest};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};

use crate::actions::{self, Act};
use crate::module::{Action, Module};
use crate::{Ctx, Result, Store, now, schedules, uid};

pub static MODULE: Module = Module {
    name: "calendar_link",
    actions: &[Action { name: "calendar.link", run: link }, Action { name: "calendar.off", run: off }],
    present: Some(|_, items| {
        for item in items.iter_mut().filter(|item| item["kind"] == "calendarLink") {
            if let Some(fields) = item.as_object_mut() {
                fields.shift_remove("digest");
            }
        }
        Ok(())
    }),
    ..Module::NONE
};

fn hex(secret: &str) -> String {
    digest(&SHA256, secret.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn record(ctx: &Ctx, outcome: &str) -> Result<()> {
    actions::add(ctx, &Act { kind: "setting", destination: "calendar link", outcome, ..Act::default() })
}

fn forget(ctx: &Ctx) -> Result<bool> {
    let mine: Vec<_> = ctx.all("calendarLink")?.into_iter().filter(|item| item.owner == ctx.actor).collect();
    for item in &mine {
        ctx.delete(item)?;
    }
    Ok(!mine.is_empty())
}

/// A new address. The one before it stops working.
fn link(ctx: &Ctx, _: Value) -> Result<Value> {
    let replaced = forget(ctx)?;
    let secret = format!("{}{}", uid(), uid()).replace('-', "");
    record(ctx, if replaced { "reset" } else { "created" })?;
    ctx.create("calendarLink", json!({"digest": hex(&secret), "made": now()}), "private")?;
    Ok(json!({"path": format!("/calendar/{secret}.ics")}))
}

fn off(ctx: &Ctx, _: Value) -> Result<Value> {
    if forget(ctx)? {
        record(ctx, "turned off")?;
    }
    Ok(Value::Null)
}

/// The calendar behind `secret`, when it belongs to `actor`.
pub fn open(store: &Store, actor: &str, secret: &str) -> Result<Option<String>> {
    let wid: Option<String> = store.read(|db| {
        Ok(db
            .query_row(
                "SELECT workspace FROM entries WHERE kind='calendarLink' AND owner=?1 AND json_extract(data,'$.digest')=?2",
                params![actor, hex(secret)],
                |r| r.get(0),
            )
            .optional()?)
    })?;
    wid.map(|wid| store.view(&wid, actor, schedules::calendar)).transpose()
}
