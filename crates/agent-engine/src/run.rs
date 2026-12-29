//! The approval-aware tool loop. Every way out leaves a [`Transcript`] that can be saved, and
//! calling [`run`] again continues from it.

use std::collections::{HashMap, HashSet};

use futures::future::join_all;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::types::*;
use crate::wire::call_id;

/// A call that failed this often with the same input is not made again.
const SAME_FAILURES: usize = 2;
const TOGETHER: usize = 6;

#[derive(Clone, Debug)]
pub struct Limits {
    /// Answers the model may give before the run ends.
    pub steps: u32,
    /// Tokens read and written over the whole run.
    pub tokens: u64,
    /// Tokens in one answer.
    pub answer: u32,
    /// Characters of one tool result the model sees.
    pub result: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { steps: 40, tokens: 1_000_000, answer: 16_000, result: 40_000 }
    }
}

/// The tool a host lists when the model may ask the person a question.
pub fn ask_user_tool() -> ToolSpec {
    ToolSpec {
        name: ASK_USER.into(),
        description: "Ask the person one question and wait for the answer. Use it only when you cannot go on without it. Pass options when a few short choices fit.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "question": { "type": "string" },
                "options": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional short choices the person can click instead of typing an answer."
                }
            },
            "required": ["question"],
        }),
        risk: Risk::Read,
    }
}

fn error(content: impl Into<String>) -> ToolReply {
    ToolReply { content: content.into(), is_error: true }
}

fn limit(message: impl Into<String>) -> Outcome {
    Outcome::Failed(EngineError::Limit { message: message.into() })
}

/// Runs until the model is done, needs the person, reaches a limit or fails. A failure is reported
/// as it is. The run never moves to another model.
#[allow(clippy::too_many_arguments)]
pub async fn run(
    provider: &dyn Provider,
    system: &str,
    model: &str,
    effort: Effort,
    transcript: &mut Transcript,
    host: &dyn ToolHost,
    limits: &Limits,
    cancel: &CancellationToken,
) -> Outcome {
    let tools = host.tools();
    loop {
        if let Some(outcome) = work(&tools, transcript, host, limits, cancel).await {
            return outcome;
        }
        if cancel.is_cancelled() {
            return Outcome::Failed(EngineError::Cancelled);
        }
        if transcript.steps >= limits.steps {
            return limit(format!(
                "Stopped after {} steps without finishing. Split the work into smaller parts.",
                transcript.steps
            ));
        }
        let used = transcript.usage.input + transcript.usage.output + transcript.unreported;
        if used >= limits.tokens {
            let about = if transcript.unreported > 0 { "about " } else { "" };
            return limit(format!("Stopped after using {about}{used} tokens, the limit for one run."));
        }
        let request = ChatRequest {
            model: model.into(),
            system: system.into(),
            messages: transcript.messages.clone(),
            tools: tools.clone(),
            effort,
            max_tokens: limits.answer,
        };
        let turn = match provider.stream(&request, &|delta| host.event(RunEvent::Delta(delta)), cancel).await {
            Ok(turn) => turn,
            Err(error) => return Outcome::Failed(error),
        };
        transcript.steps += 1;
        transcript.usage += turn.usage;
        if turn.usage == Usage::default() {
            transcript.unreported += guess(&request, &turn.blocks);
        }
        host.event(RunEvent::Usage(transcript.usage));
        if let Some(outcome) = take(provider.name(), turn, transcript) {
            return outcome;
        }
    }
}

/// Tokens read and written, at about four bytes each. Pictures do not count by their size.
pub(crate) fn guess(request: &ChatRequest, written: &[Block]) -> u64 {
    let size = |blocks: &[Block]| -> usize {
        let written = blocks.iter().filter(|block| !matches!(block, Block::Image { .. }));
        written.map(|block| json!(block).to_string().len()).sum()
    };
    let read: usize = request.messages.iter().map(|message| size(&message.blocks)).sum();
    let bytes = request.system.len() + json!(request.tools).to_string().len() + read + size(written);
    bytes as u64 / 4
}

/// Adds a finished turn to the transcript. Returns the outcome unless tools have to run first.
fn take(provider: &str, turn: Turn, transcript: &mut Transcript) -> Option<Outcome> {
    let Turn { mut blocks, stop, .. } = turn;
    if stop != Stop::ToolUse {
        // A call the model did not finish has no result, and every provider refuses to replay one.
        blocks.retain(|block| !matches!(block, Block::ToolUse { .. }));
    }
    if stop == Stop::MaxTokens {
        // The same goes for reasoning without the text or call it led to.
        while !matches!(blocks.last(), None | Some(Block::Text { .. })) {
            blocks.pop();
        }
    }
    // Some servers repeat ids or send none. An approval must never fit a second call.
    let before = transcript.messages.iter().flat_map(|message| &message.blocks);
    let mut used: HashSet<String> = before.filter_map(id_of).collect();
    for block in &mut blocks {
        if let Block::ToolUse { id, .. } = block
            && (id.is_empty() || !used.insert(id.clone()))
        {
            *id = call_id();
        }
    }
    let text = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>()
        .trim()
        .to_owned();
    let calls: Vec<ToolCall> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::ToolUse { id, name, input } => {
                Some(ToolCall { id: id.clone(), name: name.clone(), input: input.clone() })
            }
            _ => None,
        })
        .collect();
    if stop != Stop::Refused && (!text.is_empty() || !calls.is_empty()) {
        transcript.messages.push(Message { role: Role::Assistant, blocks });
    }
    let failed = |message: &str, retryable| {
        let error = EngineError::Provider { provider: provider.into(), message: message.into(), retryable };
        Some(Outcome::Failed(error))
    };
    match stop {
        Stop::Refused => failed("the model declined this request", false),
        Stop::MaxTokens if text.is_empty() => {
            Some(limit("The answer reached its length limit before it was usable. Ask for less at once."))
        }
        Stop::MaxTokens => Some(Outcome::Done(format!("{text}\n\n[The answer reached its length limit and stops here.]"))),
        _ if !calls.is_empty() => {
            transcript.pending = calls;
            None
        }
        _ if text.is_empty() => failed("the answer was empty", true),
        _ => Some(Outcome::Done(text)),
    }
}

fn id_of(block: &Block) -> Option<String> {
    if let Block::ToolUse { id, .. } = block { Some(id.clone()) } else { None }
}

/// What is known about a call before anyone is asked or anything runs.
enum Check {
    Fine(Risk),
    Wrong(ToolReply),
    Stop(Outcome),
}

fn check(call: &ToolCall, tools: &[ToolSpec], transcript: &Transcript) -> Check {
    let failures = failures(call, transcript);
    if failures > SAME_FAILURES {
        return Check::Stop(limit(format!("Stopped because the same {} call kept failing.", call.name)));
    }
    if failures == SAME_FAILURES {
        return Check::Wrong(error(format!(
            "This exact call already failed {failures} times and was not made again. Change the input or explain what is missing."
        )));
    }
    let Some(fields) = call.input.as_object() else {
        return Check::Wrong(error("The input is not a valid JSON object. Send the call again with valid JSON."));
    };
    let Some(tool) = tools.iter().find(|tool| tool.name == call.name) else {
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        let offer = if names.is_empty() { "You have no tools.".into() } else { format!("You have: {}.", names.join(", ")) };
        return Check::Wrong(error(format!("There is no tool named {:?}. {offer}", call.name)));
    };
    let missing: Vec<&str> = tool.input_schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|field| !fields.contains_key(*field))
        .collect();
    if !missing.is_empty() {
        return Check::Wrong(error(format!("The input is missing: {}.", missing.join(", "))));
    }
    Check::Fine(tool.risk)
}

/// How often this exact call has failed in this run.
fn failures(call: &ToolCall, transcript: &Transcript) -> usize {
    let mut made = HashMap::new();
    let mut count = 0;
    for block in transcript.messages.iter().flat_map(|message| &message.blocks) {
        match block {
            Block::ToolUse { id, name, input } => {
                made.insert(id, (name, input));
            }
            Block::ToolResult { id, is_error: true, .. } if made.get(id) == Some(&(&call.name, &call.input)) => {
                count += 1;
            }
            _ => {}
        }
    }
    count
}

/// Works through the pending calls. Returns an outcome when the run cannot go on without someone.
async fn work(
    tools: &[ToolSpec],
    transcript: &mut Transcript,
    host: &dyn ToolHost,
    limits: &Limits,
    cancel: &CancellationToken,
) -> Option<Outcome> {
    while !transcript.pending.is_empty() {
        if cancel.is_cancelled() {
            return Some(Outcome::Failed(EngineError::Cancelled));
        }
        // Reads that wait side by side run together. Anything else runs alone and in order.
        let mut reads = Vec::new();
        let mut settled = None;
        for call in transcript.pending.iter().take(TOGETHER) {
            let risk = match check(call, tools, transcript) {
                Check::Fine(risk) => risk,
                Check::Wrong(reply) => {
                    settled = Some(Settled::Reply(reply));
                    break;
                }
                Check::Stop(outcome) => {
                    settled = Some(Settled::Stop(outcome));
                    break;
                }
            };
            if call.name == SLEEP {
                settled = Some(Settled::Out(Outcome::NeedsAnswer { call: call.clone(), question: String::new() }));
                break;
            }
            if call.name == ASK_USER {
                settled = Some(match call.input["question"].as_str().map(str::trim) {
                    Some(question) if !question.is_empty() => {
                        Settled::Out(Outcome::NeedsAnswer { call: call.clone(), question: question.into() })
                    }
                    _ => Settled::Reply(error("The question is empty.")),
                });
                break;
            }
            // A write is judged only when its turn has come, after everything before it has happened.
            if risk != Risk::Read && !reads.is_empty() {
                break;
            }
            match host.judge(call).await {
                Verdict::Run if risk == Risk::Read => reads.push(call.clone()),
                Verdict::Run => settled = Some(Settled::Run),
                Verdict::Ask => settled = Some(Settled::Out(Outcome::NeedsApproval(call.clone()))),
                Verdict::Refuse(reason) => settled = Some(Settled::Reply(error(reason))),
            }
            if settled.is_some() {
                break;
            }
        }
        if !reads.is_empty() {
            let replies = join_all(reads.iter().map(|call| perform(call, host, limits, cancel))).await;
            for reply in replies {
                settle(transcript, host, reply);
            }
            continue;
        }
        match settled? {
            Settled::Out(outcome) => return Some(outcome),
            Settled::Stop(outcome) => {
                // No provider accepts a conversation with a call that has no result.
                while !transcript.pending.is_empty() {
                    settle(transcript, host, error("This call was not made because the run was stopped."));
                }
                return Some(outcome);
            }
            Settled::Reply(reply) => settle(transcript, host, reply),
            Settled::Run => {
                let reply = perform(&transcript.pending[0].clone(), host, limits, cancel).await;
                settle(transcript, host, reply);
            }
        }
    }
    None
}

enum Settled {
    Run,
    Reply(ToolReply),
    Out(Outcome),
    Stop(Outcome),
}

async fn perform(call: &ToolCall, host: &dyn ToolHost, limits: &Limits, cancel: &CancellationToken) -> ToolReply {
    host.event(RunEvent::ToolStarted(call.clone()));
    let mut reply = host.call(call, cancel).await;
    let length = reply.content.chars().count();
    if length > limits.result {
        reply.content = reply.content.chars().take(limits.result).collect();
        reply.content.push_str(&format!(
            "\n\n[Shortened: the first {} of {length} characters. Ask for a smaller part to see the rest.]",
            limits.result
        ));
    }
    reply
}

/// Records the result of the first pending call.
fn settle(transcript: &mut Transcript, host: &dyn ToolHost, reply: ToolReply) {
    let call = transcript.pending.remove(0);
    let result =
        Block::ToolResult { id: call.id.clone(), content: reply.content.clone(), is_error: reply.is_error };
    // All results of one turn go back in one message, right after it.
    match transcript.messages.last_mut() {
        Some(message) if message.role == Role::User => message.blocks.push(result),
        _ => transcript.messages.push(Message { role: Role::User, blocks: vec![result] }),
    }
    host.event(RunEvent::ToolFinished { call, reply });
}

fn waiting<'a>(transcript: &'a Transcript, id: &str) -> Result<&'a ToolCall, EngineError> {
    transcript.pending.first().filter(|call| call.id == id).ok_or(EngineError::NotWaiting)
}

/// The person said yes to call `id`: makes exactly that call. Continue with [`run`].
pub async fn approve(
    id: &str,
    transcript: &mut Transcript,
    host: &dyn ToolHost,
    limits: &Limits,
    cancel: &CancellationToken,
) -> Result<(), EngineError> {
    let call = waiting(transcript, id)?.clone();
    if cancel.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    let reply = perform(&call, host, limits, cancel).await;
    settle(transcript, host, reply);
    Ok(())
}

/// The host already made the approved call itself and has its result. Continue with [`run`].
pub fn record(
    id: &str,
    transcript: &mut Transcript,
    host: &dyn ToolHost,
    reply: ToolReply,
) -> Result<(), EngineError> {
    waiting(transcript, id)?;
    settle(transcript, host, reply);
    Ok(())
}

/// The person said no. Their reason goes to the model. Continue with [`run`].
pub fn refuse(
    id: &str,
    transcript: &mut Transcript,
    host: &dyn ToolHost,
    reason: &str,
) -> Result<(), EngineError> {
    let reason = reason.trim();
    let reply = if reason.is_empty() {
        error("The person refused this. Do not try it again. Continue without it or explain what is left.")
    } else {
        error(format!("The person refused this and said: {reason}"))
    };
    record(id, transcript, host, reply)
}

/// The person answered an `ask_user` question. Continue with [`run`].
pub fn answer(id: &str, transcript: &mut Transcript, host: &dyn ToolHost, text: &str) -> Result<(), EngineError> {
    if ![ASK_USER, SLEEP].contains(&waiting(transcript, id)?.name.as_str()) {
        return Err(EngineError::NotWaiting);
    }
    record(id, transcript, host, ToolReply { content: text.into(), is_error: false })
}
