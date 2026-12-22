//! Small readers shared by the provider adapters.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub(crate) fn u(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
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

/// An id for a call whose provider did not give one, unique across restarts.
pub(crate) fn call_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_micros());
    format!("call_{now:x}_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}
