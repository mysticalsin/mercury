use serde::Serialize;
use serde_json::{Map, Value};

/// One independently authorized record: a fixed envelope plus type-specific `data`.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub workspace: String,
    pub kind: String,
    pub owner: String,
    /// `private`, `workspace` or `room`.
    pub scope: String,
    pub created: i64,
    pub updated: i64,
    pub version: i64,
    pub data: Map<String, Value>,
}

static NULL: Value = Value::Null;

pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The first `count` characters.
pub fn clip(text: &str, count: usize) -> String {
    text.chars().take(count).collect()
}

impl Entry {
    pub fn get(&self, key: &str) -> &Value {
        self.data.get(key).unwrap_or(&NULL)
    }
    /// Empty when missing or not a string.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).as_str().unwrap_or("")
    }
    pub fn int(&self, key: &str) -> i64 {
        self.get(key).as_i64().unwrap_or(0)
    }
    /// Present and not empty, zero, false or null.
    pub fn has(&self, key: &str) -> bool {
        truthy(self.get(key))
    }
    pub fn items(&self, key: &str) -> &[Value] {
        self.get(key).as_array().map_or(&[], Vec::as_slice)
    }
    pub fn strings(&self, key: &str) -> Vec<String> {
        self.items(key).iter().filter_map(|v| v.as_str().map(String::from)).collect()
    }
    pub fn contains(&self, key: &str, value: &str) -> bool {
        self.items(key).iter().any(|v| v.as_str() == Some(value))
    }
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> &mut Self {
        self.data.insert(key.into(), value.into());
        self
    }
    pub fn remove(&mut self, key: &str) -> Value {
        self.data.shift_remove(key).unwrap_or(Value::Null)
    }
    pub fn push(&mut self, key: &str, value: impl Into<Value>) {
        let list = self.data.entry(key).or_insert_with(|| Value::Array(vec![]));
        if let Value::Array(items) = list {
            items.push(value.into());
        }
    }
    /// Copy every field of an object into `data`.
    pub fn update(&mut self, fields: Value) -> &mut Self {
        if let Value::Object(map) = fields {
            self.data.extend(map);
        }
        self
    }
    /// The flat JSON object the API returns.
    pub fn view(&self) -> Value {
        let mut out = self.data.clone();
        for (key, value) in [
            ("id", Value::from(self.id.as_str())),
            ("workspace", self.workspace.as_str().into()),
            ("kind", self.kind.as_str().into()),
            ("owner", self.owner.as_str().into()),
            ("scope", self.scope.as_str().into()),
            ("created", self.created.into()),
            ("updated", self.updated.into()),
            ("version", self.version.into()),
        ] {
            out.insert(key.into(), value);
        }
        Value::Object(out)
    }
}

impl Serialize for Entry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.view().serialize(serializer)
    }
}
