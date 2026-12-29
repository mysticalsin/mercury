use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent_engine::*;
use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// A model that follows a script and records what it was shown.
#[derive(Default)]
struct Script {
    turns: Mutex<VecDeque<Result<Turn, EngineError>>>,
    seen: Mutex<Vec<ChatRequest>>,
}

fn script(turns: impl IntoIterator<Item = Turn>) -> Script {
    Script { turns: Mutex::new(turns.into_iter().map(Ok).collect()), ..Script::default() }
}

fn says(text: &str) -> Turn {
    Turn { blocks: vec![Block::Text { text: text.into() }], stop: Stop::End, usage: Usage { input: 10, output: 5, cached: 2 } }
}

fn calls(list: &[(&str, &str, Value)]) -> Turn {
    let blocks = list
        .iter()
        .map(|(id, name, input)| Block::ToolUse { id: (*id).into(), name: (*name).into(), input: input.clone() })
        .collect();
    Turn { blocks, stop: Stop::ToolUse, usage: Usage { input: 10, output: 5, cached: 0 } }
}

#[async_trait]
impl Provider for Script {
    fn name(&self) -> &str {
        "Script"
    }
    fn on_device(&self) -> bool {
        true
    }
    async fn models(&self) -> Result<Vec<ModelInfo>, EngineError> {
        Ok(vec![])
    }
    async fn stream(&self, request: &ChatRequest, sink: &(dyn Fn(Delta) + Send + Sync), _: &CancellationToken) -> Result<Turn, EngineError> {
        self.seen.lock().unwrap().push(request.clone());
        let turn = self.turns.lock().unwrap().pop_front().expect("the model was asked once too often")?;
        for block in &turn.blocks {
            if let Block::Text { text } = block {
                sink(Delta::Text(text.clone()));
            }
        }
        Ok(turn)
    }
}

/// `look` and `peek` read, `save` writes, `send` always asks, `never` is refused, `flaky` fails.
#[derive(Default)]
struct Host {
    log: Mutex<Vec<String>>,
    events: Mutex<Vec<String>>,
    running: AtomicUsize,
    most: AtomicUsize,
    judged: Mutex<Vec<String>>,
}

impl Host {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

#[async_trait]
impl ToolHost for Host {
    fn tools(&self) -> Vec<ToolSpec> {
        let tool = |name: &str, risk| ToolSpec {
            name: name.into(),
            description: name.into(),
            input_schema: json!({ "type": "object", "properties": { "at": { "type": "string" } }, "required": ["at"] }),
            risk,
        };
        vec![
            tool("look", Risk::Read),
            tool("peek", Risk::Read),
            tool("save", Risk::Write),
            tool("send", Risk::High),
            tool("never", Risk::Write),
            tool("flaky", Risk::Read),
            ask_user_tool(),
        ]
    }
    async fn judge(&self, call: &ToolCall) -> Verdict {
        self.judged.lock().unwrap().push(call.name.clone());
        match call.name.as_str() {
            "send" => Verdict::Ask,
            "never" => Verdict::Refuse("This room does not allow it.".into()),
            _ => Verdict::Run,
        }
    }
    async fn call(&self, call: &ToolCall, cancel: &CancellationToken) -> ToolReply {
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        self.log.lock().unwrap().push(format!("+{} {}", call.name, call.input["at"].as_str().unwrap()));
        tokio::select! {
            _ = cancel.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(30)) => {}
        }
        self.log.lock().unwrap().push(format!("-{} {}", call.name, call.input["at"].as_str().unwrap()));
        self.running.fetch_sub(1, Ordering::SeqCst);
        match call.input["at"].as_str().unwrap() {
            "long" => ToolReply { content: "é".repeat(500), is_error: false },
            at => ToolReply { content: format!("{} {at}", call.name), is_error: call.name == "flaky" },
        }
    }
    fn event(&self, event: RunEvent) {
        self.events.lock().unwrap().push(match event {
            RunEvent::Delta(Delta::Text(text)) => format!("text {text}"),
            RunEvent::Delta(Delta::Thinking(text)) => format!("thinking {text}"),
            RunEvent::ToolStarted(call) => format!("start {}", call.id),
            RunEvent::ToolFinished { call, reply } => format!("end {} {}", call.id, reply.is_error),
            RunEvent::Usage(usage) => format!("usage {}", usage.input),
        });
    }
}

fn begin() -> Transcript {
    Transcript { messages: vec![Message::text(Role::User, "Go")], ..Transcript::default() }
}

fn limits() -> Limits {
    Limits { steps: 6, tokens: 1000, answer: 100, result: 100 }
}

async fn go(model: &Script, transcript: &mut Transcript, host: &Host) -> Outcome {
    // Every stop must survive being saved and loaded, so every run here starts from saved text.
    *transcript = serde_json::from_str(&serde_json::to_string(transcript).unwrap()).unwrap();
    run(model, "sys", "m1", Effort::High, transcript, host, &limits(), &CancellationToken::new()).await
}

fn results(transcript: &Transcript) -> Vec<(String, String, bool)> {
    let blocks = transcript.messages.iter().flat_map(|message| &message.blocks);
    blocks
        .filter_map(|block| match block {
            Block::ToolResult { id, content, is_error } => Some((id.clone(), content.clone(), *is_error)),
            _ => None,
        })
        .collect()
}

fn at(place: &str) -> Value {
    json!({ "at": place })
}

#[tokio::test]
async fn a_run_calls_tools_and_ends_with_the_answer() {
    let model = script([calls(&[("1", "look", at("a"))]), says(" Done. ")]);
    let (host, mut transcript) = (Host::default(), begin());
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("Done.".into()));
    assert_eq!((transcript.steps, transcript.usage), (2, Usage { input: 20, output: 10, cached: 2 }));
    assert_eq!(*host.events.lock().unwrap(), ["usage 10", "start 1", "end 1 false", "text  Done. ", "usage 20"]);
    let seen = model.seen.lock().unwrap();
    assert_eq!((seen[1].system.as_str(), seen[1].model.as_str(), seen[1].effort, seen[1].max_tokens), ("sys", "m1", Effort::High, 100));
    assert_eq!(seen[1].messages.len(), 3);
    assert_eq!(seen[1].tools.len(), 7);
}

#[tokio::test]
async fn reads_run_together_and_writes_run_alone_in_order() {
    let model = script([
        calls(&[("1", "look", at("a")), ("2", "peek", at("b")), ("3", "save", at("c")), ("4", "save", at("d")), ("5", "look", at("e"))]),
        says("ok"),
    ]);
    let (host, mut transcript) = (Host::default(), begin());
    go(&model, &mut transcript, &host).await;
    let log = host.log();
    assert_eq!(log[..2], ["+look a", "+peek b"], "both reads start before either ends");
    assert_eq!(log[4..], ["+save c", "-save c", "+save d", "-save d", "+look e", "-look e"]);
    assert_eq!(host.most.load(Ordering::SeqCst), 2);
    let order: Vec<String> = results(&transcript).into_iter().map(|(id, ..)| id).collect();
    assert_eq!(order, ["1", "2", "3", "4", "5"]);
    assert_eq!(transcript.messages.len(), 4, "all results of a turn share one message");
}

#[tokio::test]
async fn an_approval_waits_survives_a_restart_and_makes_exactly_that_call() {
    let model = script([calls(&[("1", "save", at("a")), ("2", "send", at("b")), ("3", "save", at("c"))]), says("Sent.")]);
    let (host, mut transcript) = (Host::default(), begin());
    let wanted = ToolCall { id: "2".into(), name: "send".into(), input: at("b") };
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::NeedsApproval(wanted.clone()));
    assert_eq!(host.log(), ["+save a", "-save a"], "nothing after the question has run");
    assert_eq!(transcript.pending[0], wanted);

    // Asking again without an answer waits again and sends nothing to the model.
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::NeedsApproval(wanted));
    assert_eq!(model.seen.lock().unwrap().len(), 1);

    let cancel = CancellationToken::new();
    assert_eq!(approve("3", &mut transcript, &host, &limits(), &cancel).await, Err(EngineError::NotWaiting));
    let mut loaded: Transcript = serde_json::from_str(&serde_json::to_string(&transcript).unwrap()).unwrap();
    approve("2", &mut loaded, &host, &limits(), &cancel).await.unwrap();
    assert_eq!(approve("2", &mut loaded, &host, &limits(), &cancel).await, Err(EngineError::NotWaiting), "once only");
    assert_eq!(go(&model, &mut loaded, &host).await, Outcome::Done("Sent.".into()));
    assert_eq!(host.log()[2..], ["+send b", "-send b", "+save c", "-save c"]);
}

/// Some servers number the calls of every turn from the start.
#[tokio::test]
async fn an_approval_covers_one_call_even_when_the_model_repeats_an_id() {
    let model = script([
        calls(&[("call_0", "send", at("a"))]),
        calls(&[("call_0", "send", at("b")), ("call_0", "save", at("c")), ("", "save", at("d"))]),
        says("ok"),
    ]);
    let (host, mut transcript, cancel) = (Host::default(), begin(), CancellationToken::new());
    let Outcome::NeedsApproval(first) = go(&model, &mut transcript, &host).await else { panic!() };
    approve(&first.id, &mut transcript, &host, &limits(), &cancel).await.unwrap();
    let Outcome::NeedsApproval(second) = go(&model, &mut transcript, &host).await else { panic!() };
    assert_eq!(second.input, at("b"));
    let again = approve(&first.id, &mut transcript, &host, &limits(), &cancel).await;
    assert_eq!(again, Err(EngineError::NotWaiting), "the first yes was not for this call");
    assert_eq!(host.log(), ["+send a", "-send a"]);
    approve(&second.id, &mut transcript, &host, &limits(), &cancel).await.unwrap();
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("ok".into()));

    let made: Vec<_> = transcript.messages.iter().flat_map(|message| &message.blocks).filter_map(|block| match block {
        Block::ToolUse { id, input, .. } => Some((id.clone(), format!("{} {}", if input == &at("a") || input == &at("b") { "send" } else { "save" }, input["at"].as_str().unwrap()))),
        _ => None,
    }).collect();
    let answered: Vec<_> = results(&transcript).into_iter().map(|(id, content, _)| (id, content)).collect();
    assert_eq!(made, answered, "every result names its own call");
    let ids: std::collections::HashSet<_> = made.iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 4);
}

#[tokio::test]
async fn an_approval_after_stopping_makes_no_call() {
    let model = script([calls(&[("1", "send", at("a"))])]);
    let (host, mut transcript, cancel) = (Host::default(), begin(), CancellationToken::new());
    go(&model, &mut transcript, &host).await;
    cancel.cancel();
    let outcome = approve("1", &mut transcript, &host, &limits(), &cancel).await;
    assert_eq!((outcome, host.log().len(), transcript.pending.len()), (Err(EngineError::Cancelled), 0, 1));
}

#[tokio::test]
async fn a_refusal_reaches_the_model_with_the_reason() {
    let model = script([calls(&[("1", "send", at("a"))]), calls(&[("2", "send", at("b"))]), says("Understood.")]);
    let (host, mut transcript) = (Host::default(), begin());
    go(&model, &mut transcript, &host).await;
    refuse("1", &mut transcript, &host, " Wrong person. ").unwrap();
    go(&model, &mut transcript, &host).await;
    refuse("2", &mut transcript, &host, "").unwrap();
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("Understood.".into()));
    assert!(host.log().is_empty());
    let results = results(&transcript);
    assert_eq!(results[0], ("1".into(), "The person refused this and said: Wrong person.".into(), true));
    assert!(results[1].1.contains("refused") && results[1].2);
}

#[tokio::test]
async fn a_host_can_record_the_result_of_a_call_it_made_itself() {
    let model = script([calls(&[("1", "send", at("a"))]), says("Sent.")]);
    let (host, mut transcript) = (Host::default(), begin());
    go(&model, &mut transcript, &host).await;
    record("1", &mut transcript, &host, ToolReply { content: "Receipt 7".into(), is_error: false }).unwrap();
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("Sent.".into()));
    assert!(host.log().is_empty());
    assert_eq!(results(&transcript), [("1".into(), "Receipt 7".into(), false)]);
}

#[tokio::test]
async fn a_question_waits_for_the_answer() {
    let model = script([
        calls(&[("1", ASK_USER, json!({ "question": " " }))]),
        calls(&[("2", ASK_USER, json!({ "question": "Which city?" }))]),
        says("Paris it is."),
    ]);
    let (host, mut transcript) = (Host::default(), begin());
    let call = ToolCall { id: "2".into(), name: ASK_USER.into(), input: json!({ "question": "Which city?" }) };
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::NeedsAnswer { call, question: "Which city?".into() });
    assert!(results(&transcript)[0].2, "an empty question goes back to the model");
    answer("2", &mut transcript, &host, "Paris").unwrap();
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("Paris it is.".into()));
    assert_eq!(results(&transcript)[1], ("2".into(), "Paris".into(), false));
    assert!(host.judged.lock().unwrap().is_empty() && host.log().is_empty(), "the host never sees the reserved tool");

    let model = script([calls(&[("1", "send", at("a"))])]);
    let mut transcript = begin();
    go(&model, &mut transcript, &host).await;
    assert_eq!(answer("1", &mut transcript, &host, "yes"), Err(EngineError::NotWaiting), "an answer is not an approval");
}

#[tokio::test]
async fn mistakes_and_refusals_go_back_to_the_model() {
    let model = script([
        calls(&[
            ("1", "nothing", at("a")),
            ("2", "look", Value::String("{\"at\": \"a".into())),
            ("3", "look", json!({})),
            ("4", "never", at("a")),
        ]),
        says("Sorry."),
    ]);
    let (host, mut transcript) = (Host::default(), begin());
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("Sorry.".into()));
    assert!(host.log().is_empty());
    let results = results(&transcript);
    assert!(results.iter().all(|(_, _, is_error)| *is_error));
    for (result, part) in results.iter().zip(["no tool named \"nothing\"", "not a valid JSON object", "missing: at", "does not allow"]) {
        assert!(result.1.contains(part), "{result:?}");
    }
}

#[tokio::test]
async fn the_same_failing_call_is_not_made_forever() {
    let same = || calls(&[("1", "flaky", at("a"))]);
    let model = script([same(), same(), same(), same()]);
    let (host, mut transcript) = (Host::default(), begin());
    let outcome = go(&model, &mut transcript, &host).await;
    let Outcome::Failed(EngineError::Limit { message }) = outcome else { panic!("{outcome:?}") };
    assert!(message.contains("same flaky call"), "{message}");
    assert_eq!(host.log().len(), 4, "made twice, then explained once, then ended");
    assert!(results(&transcript)[2].1.contains("was not made again"));

    // Another input is another call.
    let model = script(["a", "b", "c", "d"].map(|place| calls(&[("1", "flaky", at(place))])).into_iter().chain([says("ok")]));
    let mut transcript = begin();
    assert_eq!(go(&model, &mut transcript, &Host::default()).await, Outcome::Done("ok".into()));
}

#[tokio::test]
async fn a_run_stopped_for_repeating_itself_can_go_on() {
    let same = || calls(&[("1", "flaky", at("a")), ("2", "save", at("b"))]);
    let model = script([same(), same(), same(), same(), says("I will explain.")]);
    let (host, mut transcript) = (Host::default(), begin());
    let outcome = go(&model, &mut transcript, &host).await;
    assert!(matches!(outcome, Outcome::Failed(EngineError::Limit { .. })), "{outcome:?}");
    assert_eq!(results(&transcript).len(), 8, "every call has a result, or no provider accepts the conversation");
    assert_eq!(host.log().iter().filter(|line| *line == "+save b").count(), 3, "nothing runs after the stop");
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("I will explain.".into()));
}

#[tokio::test]
async fn step_and_token_limits_end_with_a_clear_message() {
    let endless = |n: usize| script((0..n).map(|i| calls(&[("1", "look", at(&i.to_string()))])));
    let mut transcript = begin();
    let outcome = go(&endless(6), &mut transcript, &Host::default()).await;
    let Outcome::Failed(error) = outcome else { panic!("{outcome:?}") };
    assert_eq!(error.to_string(), "Stopped after 6 steps without finishing. Split the work into smaller parts.");
    assert!(transcript.pending.is_empty(), "the last calls have their results");

    let mut costly = calls(&[("1", "look", at("a"))]);
    costly.usage.input = 2000;
    let outcome = go(&script([costly]), &mut begin(), &Host::default()).await;
    let Outcome::Failed(error) = outcome else { panic!("{outcome:?}") };
    assert_eq!(error.to_string(), "Stopped after using 2005 tokens, the limit for one run.");
}

#[tokio::test]
async fn the_token_limit_holds_when_a_provider_reports_no_usage() {
    let silent = |n: usize| Turn { usage: Usage::default(), ..calls(&[("1", "look", json!({ "at": n.to_string(), "why": "é".repeat(400) }))]) };
    let model = script((0..6).map(silent));
    let mut transcript = begin();
    let outcome = go(&model, &mut transcript, &Host::default()).await;
    let Outcome::Failed(EngineError::Limit { message }) = outcome else { panic!("{outcome:?}") };
    assert!(message.starts_with("Stopped after using about ") && message.ends_with(" tokens, the limit for one run."), "{message}");
    assert!(transcript.steps < 6 && transcript.usage == Usage::default(), "a guess is not shown as usage: {transcript:?}");
}

#[tokio::test]
async fn a_long_result_is_shortened_with_a_note() {
    let model = script([calls(&[("1", "look", at("long"))]), says("ok")]);
    let mut transcript = begin();
    go(&model, &mut transcript, &Host::default()).await;
    let content = &results(&transcript)[0].1;
    assert!(content.starts_with(&"é".repeat(100)) && !content.contains(&"é".repeat(101)));
    assert!(content.ends_with("[Shortened: the first 100 of 500 characters. Ask for a smaller part to see the rest.]"));
}

#[tokio::test]
async fn unfinished_refused_and_empty_answers_are_not_presented_as_done() {
    let end = |stop, blocks| async move {
        let mut transcript = begin();
        let outcome = go(&script([Turn { blocks, stop, usage: Usage::default() }]), &mut transcript, &Host::default()).await;
        (outcome, transcript)
    };
    let text = |text: &str| Block::Text { text: text.into() };
    let call = || Block::ToolUse { id: "1".into(), name: "save".into(), input: at("a") };

    let (outcome, transcript) = end(Stop::MaxTokens, vec![text("Half"), call()]).await;
    assert_eq!(outcome, Outcome::Done("Half\n\n[The answer reached its length limit and stops here.]".into()));
    assert_eq!(transcript.messages[1].blocks, [text("Half")], "an unfinished call is neither run nor replayed");
    assert!(matches!(end(Stop::MaxTokens, vec![call()]).await.0, Outcome::Failed(EngineError::Limit { .. })));
    let thought = Block::Native { provider: "Script".into(), value: json!({ "type": "reasoning" }) };
    let (_, transcript) = end(Stop::MaxTokens, vec![thought.clone(), text("Half"), thought.clone(), call()]).await;
    assert_eq!(transcript.messages[1].blocks, [thought, text("Half")], "reasoning is not replayed without what it led to");
    let (outcome, transcript) = end(Stop::Refused, vec![text("No")]).await;
    assert!(matches!(outcome, Outcome::Failed(EngineError::Provider { retryable: false, .. })));
    assert_eq!(transcript.messages.len(), 1, "a declined answer is not part of the conversation");
    let (outcome, transcript) = end(Stop::End, vec![]).await;
    assert!(matches!(outcome, Outcome::Failed(EngineError::Provider { retryable: true, .. })));
    assert_eq!(transcript.messages.len(), 1, "retrying starts from the same question");
}

#[tokio::test]
async fn a_provider_failure_is_reported_and_can_be_retried_from_the_transcript() {
    let down = EngineError::Unreachable { provider: "Script".into() };
    let model = script([calls(&[("1", "save", at("a"))])]);
    model.turns.lock().unwrap().push_back(Err(down.clone()));
    model.turns.lock().unwrap().push_back(Ok(says("ok")));
    let (host, mut transcript) = (Host::default(), begin());
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Failed(down));
    assert_eq!(go(&model, &mut transcript, &host).await, Outcome::Done("ok".into()));
    assert_eq!(host.log(), ["+save a", "-save a"], "work already done is not repeated");
}

#[tokio::test]
async fn stopping_ends_the_run_and_keeps_the_transcript_whole() {
    struct Stopping(Host, CancellationToken);
    #[async_trait]
    impl ToolHost for Stopping {
        fn tools(&self) -> Vec<ToolSpec> {
            self.0.tools()
        }
        async fn judge(&self, call: &ToolCall) -> Verdict {
            self.0.judge(call).await
        }
        async fn call(&self, call: &ToolCall, cancel: &CancellationToken) -> ToolReply {
            self.1.cancel();
            self.0.call(call, cancel).await
        }
        fn event(&self, event: RunEvent) {
            self.0.event(event);
        }
    }
    let cancel = CancellationToken::new();
    let host = Stopping(Host::default(), cancel.clone());
    let model = script([calls(&[("1", "save", at("a")), ("2", "save", at("b"))])]);
    let mut transcript = begin();
    let outcome = run(&model, "", "m1", Effort::Auto, &mut transcript, &host, &limits(), &cancel).await;
    assert_eq!(outcome, Outcome::Failed(EngineError::Cancelled));
    assert_eq!(host.0.log(), ["+save a", "-save a"]);
    assert_eq!((results(&transcript).len(), transcript.pending.len()), (1, 1));
}
