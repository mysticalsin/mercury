// STUB: replaced at merge
use serde_json::{Map, Value, json};

use crate::{Ctx, Result};

pub fn personal(ctx: &Ctx) -> Result<Map<String, Value>> {
    let saved: String = ctx.db.query_row("SELECT prefs FROM accounts WHERE address=?", [&ctx.actor], |r| r.get(0))?;
    let Value::Object(mut prefs) = json!({
        "zone": "Automatic", "pause": 0, "banners": false, "notify": "Needs you", "notch": false, "discreet": false
    }) else {
        unreachable!("literal object")
    };
    prefs.extend(serde_json::from_str::<Map<String, Value>>(&saved)?);
    Ok(prefs)
}
