//! The contract between Mercury and every model it can run on.

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text { text: String },
    Image { media_type: String, data: String },
    /// Reasoning. With a signature it is Claude's and must be replayed unchanged on the next turn.
    Thinking { text: String, signature: String },
    /// An item only `provider` understands, replayed to it unchanged and to nobody else.
    Native { provider: String, value: Value },
    /// `input` is a JSON string instead of an object when the model wrote invalid JSON.
    ToolUse { id: String, name: String, input: Value },
    ToolResult { id: String, content: String, is_error: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub blocks: Vec<Block>,
}

impl Message {
    pub fn text(role: Role, text: impl Into<String>) -> Self {
        Self { role, blocks: vec![Block::Text { text: text.into() }] }
    }
}

/// What a tool can do to the outside world. The host decides who must approve it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    /// Observes only.
    Read,
    /// Changes something Mercury can undo.
    Write,
    /// Sends, deletes, spends or executes. Always needs an explicit yes.
    High,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub risk: Risk,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolReply {
    pub content: String,
    pub is_error: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effort {
    #[default]
    Auto,
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Everything the model read, including the cached part.
    pub input: u64,
    pub output: u64,
    /// The part of `input` that came from the provider's cache.
    pub cached: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, other: Self) {
        self.input += other.input;
        self.output += other.output;
        self.cached += other.cached;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// `"<Provider> · <model>"`, the exact string stored on agents and threads.
    pub label: String,
    pub provider: String,
    pub model: String,
    /// True when no request leaves this computer.
    pub on_device: bool,
    pub tools: bool,
    pub images: bool,
}

#[derive(Clone, Debug)]
pub struct ChatRequest {
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub effort: Effort,
    pub max_tokens: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    End,
    ToolUse,
    MaxTokens,
    Refused,
}

/// One complete assistant turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub blocks: Vec<Block>,
    pub stop: Stop,
    pub usage: Usage,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    Text(String),
    Thinking(String),
}

/// What a program said about one limit of the plan behind it. Nothing in it is worked out here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// The program's own name for the limit, such as `five_hour`. Empty when it gave none.
    pub name: String,
    /// The share used, from 0 to 1, only when the program said it.
    #[serde(default)]
    pub used: Option<f64>,
    /// Seconds since 1970, only when the program said it.
    #[serde(default)]
    pub resets_at: Option<u64>,
    /// The limit is reached.
    #[serde(default)]
    pub out: bool,
    /// When the program said this, in seconds since 1970.
    #[serde(default)]
    pub seen: u64,
}

/// Failures are shown to the person as written. There is no silent fallback to another model.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum EngineError {
    #[error("{provider} rejected the saved key. Add a working key in Settings.")]
    Auth { provider: String },
    #[error("{provider} has no key. Add one in Settings.")]
    NoKey { provider: String },
    /// The address in the settings was not entered here, or the saved key is for another one.
    #[error("{provider}: {reason}")]
    Address { provider: String, reason: String },
    #[error("{provider} is not reachable. Check that it is running and retry.")]
    Unreachable { provider: String },
    #[error("{provider} is limiting requests. Try again in {}.", span(*seconds))]
    RateLimited { provider: String, seconds: u64 },
    /// The plan behind a program is used up. The time is only one the program reported.
    #[error("{}", used_up(provider, *resets_at))]
    UsedUp { provider: String, window: String, resets_at: Option<u64> },
    #[error("{provider} does not offer {model}. Choose another model.")]
    UnknownModel { provider: String, model: String },
    #[error("{provider} returned an error: {message}.")]
    Provider { provider: String, message: String, retryable: bool },
    /// Something the organisation does not allow, in its own words.
    #[error("{message}")]
    Policy { message: String },
    #[error("On-device only is on. {provider} would send this request off your computer. Choose a model on this computer, or {switch}.", switch = guard::policy::switch())]
    OnDeviceOnly { provider: String },
    #[error("{provider} is not signed in. Run {command} in Terminal, then try again.")]
    SignIn { provider: String, command: String },
    #[error("{label} is not set up on this computer. Choose another model.")]
    NotConfigured { label: String },
    /// A step, token or repetition limit ended the run.
    #[error("{message}")]
    Limit { message: String },
    #[error("This request was already answered.")]
    NotWaiting,
    #[error("Stopped.")]
    Cancelled,
}

fn used_up(provider: &str, resets_at: Option<u64>) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let back = resets_at.filter(|at| *at > now).map(|at| format!(" Try again in {}.", span(at - now)));
    format!("{provider} has reached a limit of your plan.{}", back.unwrap_or_default())
}

fn span(seconds: u64) -> String {
    let (count, unit) = match seconds {
        0..120 => (seconds, "second"),
        120..7200 => (seconds.div_ceil(60), "minute"),
        7200..172_800 => (seconds.div_ceil(3600), "hour"),
        _ => (seconds.div_ceil(86_400), "day"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn on_device(&self) -> bool;
    /// A provider on this computer can still pass single models on to a cloud.
    async fn model_on_device(&self, _model: &str) -> Result<bool, EngineError> {
        Ok(self.on_device())
    }
    /// Whether pictures reach this model.
    async fn can_see(&self, _model: &str) -> Result<bool, EngineError> {
        Ok(true)
    }
    /// Whether this model takes tools. A provider with models that do not has to say so here, at the
    /// latest after a server refused a request because of its tools.
    async fn can_use_tools(&self, _model: &str) -> Result<bool, EngineError> {
        Ok(true)
    }
    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError>;
    async fn stream(
        &self,
        request: &ChatRequest,
        sink: &(dyn Fn(Delta) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<Turn, EngineError>;
}

/// The host's answer before a call runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Run,
    /// Suspend the run until the person decides.
    Ask,
    /// Tell the model why it may not do this.
    Refuse(String),
}

#[derive(Clone, Debug)]
pub enum RunEvent {
    Delta(Delta),
    ToolStarted(ToolCall),
    ToolFinished { call: ToolCall, reply: ToolReply },
    /// The total for the run so far.
    Usage(Usage),
}

#[async_trait]
pub trait ToolHost: Send + Sync {
    fn tools(&self) -> Vec<ToolSpec>;
    async fn judge(&self, call: &ToolCall) -> Verdict;
    async fn call(&self, call: &ToolCall, cancel: &CancellationToken) -> ToolReply;
    fn event(&self, event: RunEvent);
}

/// Everything needed to continue a run after a restart. Persisted with the job.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub messages: Vec<Message>,
    /// Calls from the latest assistant turn that have no result yet, in order.
    pub pending: Vec<ToolCall>,
    pub steps: u32,
    pub usage: Usage,
    /// A guess for the answers whose provider did not report any usage. Only the token limit uses it.
    #[serde(default)]
    pub unreported: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done(String),
    /// `Transcript::pending[0]` waits for a yes or no.
    NeedsApproval(ToolCall),
    /// The model asked the person a question through the reserved `ask_user` tool.
    NeedsAnswer { call: ToolCall, question: String },
    Failed(EngineError),
}

/// Reserved tool. The engine turns it into [`Outcome::NeedsAnswer`].
pub const ASK_USER: &str = "ask_user";
/// Reserved tool. The run pauses like a question, and the host answers it when its wait is over.
pub const SLEEP: &str = "sleep";

impl fmt::Display for Effort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_written_in_a_readable_unit() {
        let text = |seconds| EngineError::RateLimited { provider: "P".into(), seconds }.to_string();
        assert_eq!(text(1), "P is limiting requests. Try again in 1 second.");
        assert_eq!(text(90), "P is limiting requests. Try again in 90 seconds.");
        assert_eq!(text(601), "P is limiting requests. Try again in 11 minutes.");
        assert_eq!(text(10_000), "P is limiting requests. Try again in 3 hours.");
        assert_eq!(text(400_000), "P is limiting requests. Try again in 5 days.");
    }
}
