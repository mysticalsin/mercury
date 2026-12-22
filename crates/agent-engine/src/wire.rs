//! Small readers shared by the provider adapters.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// A count. No real one comes near the bound, which keeps sums of them from overflowing.
pub(crate) fn u(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0).min(1 << 40)
}

/// Tool input exactly as the model wrote it. Anything but a JSON object stays a string, so the
/// loop can show the model its own mistake instead of running a damaged call.
pub(crate) fn parse_input(raw: &str) -> Value {
    if raw.trim().is_empty() {
        return json!({});
    }
    match serde_json::from_str(raw) {
        Ok(Value::Object(fields)) => Value::Object(fields),
        _ => Value::String(raw.into()),
    }
}

/// Providers only accept an object when the call is replayed.
pub(crate) fn input_object(input: &Value) -> Value {
    if input.is_object() { input.clone() } else { json!({ "INVALID_JSON": input }) }
}

pub(crate) fn input_text(input: &Value) -> String {
    input.as_str().map_or_else(|| input.to_string(), str::to_owned)
}

/// An id for a call whose provider did not give one.
pub(crate) fn call_id() -> String {
    format!("call_{}", unique())
}

/// Never the same twice, also across restarts.
pub(crate) fn unique() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_micros());
    format!("{now:x}_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}
