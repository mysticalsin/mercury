//! How far the person lets one agent go in one app, and which of that a tool or a call needs.

use agent_engine::Risk;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How far one agent may go on one connection. Each step includes the ones before it. Not allowed at
/// all is no entry in the list of agents. This is the one value both the agent's page and the
/// connection's page show and change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Read,
    /// Create and change.
    Change,
    Send,
    /// Everything, with a yes for every change, also on "Just do it".
    Ask,
    /// Also what deletes or pays, and whatever nobody can tell.
    All,
}

impl Level {
    /// How far it reaches. Asking first changes when a person is asked, not what can be reached.
    pub(super) fn reach(self) -> Self {
        if self == Self::Ask { Self::All } else { self }
    }

    /// As the record of actions says it.
    pub(super) fn said(self) -> &'static str {
        match self {
            Self::Read => "An agent may read with it",
            Self::Change => "An agent may create and change with it",
            Self::Send => "An agent may send with it",
            Self::Ask => "An agent may use it, asking before each change",
            Self::All => "An agent may use it for everything",
        }
    }
}

/// Words for deleting and paying.
const HARM: [&str; 17] = [
    "delete", "remove", "destroy", "trash", "purge", "erase", "wipe", "cancel", "revoke", "drop", "pay", "charge",
    "refund", "transfer", "purchase", "checkout", "withdraw",
];
const SENDS: [&str; 6] = ["send", "reply", "publish", "forward", "post", "invite"];

/// The words of `delete_all`, `deleteAll` or `chat.delete`, in lower case.
fn words(name: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (lower && c.is_uppercase()) {
            found.push(String::new());
        }
        lower = c.is_lowercase();
        if c.is_alphanumeric() {
            found.last_mut().expect("one").push(c.to_ascii_lowercase());
        }
    }
    found.retain(|word| !word.is_empty());
    found
}

fn harmful(words: &[String]) -> bool {
    words.iter().any(|word| HARM.iter().any(|harm| word.starts_with(harm)))
}

/// What a tool needs, from what its server says about it and from its name. A name can only ask
/// for more: a server that calls `delete_all` read-only is not believed.
pub(super) fn tool(said: Risk, name: &str) -> Level {
    let words = words(name);
    let first = words.first().map_or("", String::as_str);
    let sends = SENDS.contains(&first);
    match said {
        // A list of payments is not a payment, so only the verb in front counts here.
        Risk::Read if HARM.contains(&first) => Level::All,
        Risk::Read if sends => Level::Send,
        Risk::Read => Level::Read,
        _ if harmful(&words) => Level::All,
        _ if sends => Level::Send,
        Risk::Write => Level::Change,
        // It reaches outside and nothing says what it does.
        Risk::High => Level::All,
    }
}

/// What one request of an app's "change" tool needs. Only a request that says it sends is taken
/// for one. Anything else could delete or pay.
pub(super) fn request(input: &Value) -> Level {
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    let path = text("path");
    let path = path.strip_prefix("https://").map_or(path, |rest| &rest[rest.find('/').unwrap_or(rest.len())..]);
    let query = input["query"].as_object().map(|query| {
        query.iter().map(|(key, value)| format!("{key} {}", value.as_str().unwrap_or_default())).collect::<String>()
    });
    let last = words(path.trim_end_matches('/').rsplit('/').next().unwrap_or_default());
    let sends = last.iter().any(|word| word == "send" || word == "reply")
        || last.windows(2).any(|pair| pair[0] == "post" && pair[1] == "message");
    if text("method") == "POST" && sends && !harmful(&words(path)) && !harmful(&words(&query.unwrap_or_default())) {
        Level::Send
    } else {
        Level::All
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_a_tool_needs() {
        for (said, name, needs) in [
            (Risk::Read, "look", Level::Read),
            (Risk::Read, "list_payments", Level::Read),
            (Risk::Read, "deleteAll", Level::All),
            (Risk::Write, "draft", Level::Change),
            (Risk::Write, "create_payment", Level::All),
            (Risk::High, "send_message", Level::Send),
            (Risk::High, "send_money_and_pay", Level::All),
            (Risk::High, "unannotated", Level::All),
            (Risk::High, "update_record", Level::All),
        ] {
            assert_eq!(tool(said, name), needs, "{name}");
        }
    }

    #[test]
    fn what_a_request_needs() {
        let needs = |method: &str, path: &str| request(&json!({ "method": method, "path": path }));
        assert_eq!(needs("POST", "/gmail/v1/users/me/messages/send"), Level::Send);
        assert_eq!(needs("POST", "/chat.postMessage"), Level::Send);
        assert_eq!(needs("POST", "https://api.example.com/sendMessage"), Level::Send);
        for (method, path) in [
            ("DELETE", "/messages/1"),
            ("POST", "/chat.delete"),
            ("POST", "/payments/send"),
            ("POST", "/things"),
            ("PATCH", "/messages/send"),
        ] {
            assert_eq!(needs(method, path), Level::All, "{method} {path}");
        }
        let hidden = json!({ "method": "POST", "path": "/send", "query": { "action": "delete" } });
        assert_eq!(request(&hidden), Level::All);
    }
}
