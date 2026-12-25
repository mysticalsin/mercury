#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use agent_engine::cli::{Cli, Program, find, search_path};
use agent_engine::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

use crate::mock::{Mock, fail, ok};
use crate::providers::weather;

/// A stand-in program that notes how it was started and then plays back `body`.
struct Fake {
    dir: TempDir,
}

const PLACES: [&str; 2] = ["/usr/bin", "/bin"];

impl Fake {
    fn new(program: &str, body: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fake = Self { dir };
        let here = fake.dir.path().display();
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {here}/args\nenv > {here}/env\npwd > {here}/pwd\n\
             cat > {here}/stdin\ncp -r . {here}/folder 2>/dev/null\n{body}\n"
        );
        let path = fake.dir.path().join(program);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        fake
    }

    fn cli(&self, name: &str, program: Program) -> Cli {
        let places = [self.dir.path()].into_iter().chain(PLACES.map(Path::new)).map(Path::to_owned).collect();
        Cli::new(name, program, places, &self.dir.path().join("runs")).unwrap()
    }

    fn noted(&self, what: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(what)).unwrap()
    }

    fn folder_left(&self) -> usize {
        std::fs::read_dir(self.dir.path().join("runs")).map_or(0, |list| list.count())
    }
}

fn say(lines: &[Value]) -> String {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    format!("cat <<'END'\nUpdate available!\n{text}END")
}

fn request(text: &str) -> ChatRequest {
    ChatRequest {
        model: "m1".into(),
        system: "Be brief.".into(),
        messages: vec![Message::text(Role::User, text)],
        tools: vec![weather()],
        effort: Effort::Low,
        max_tokens: 1000,
    }
}

async fn ask(cli: &Cli, request: &ChatRequest) -> (Result<Turn, EngineError>, String) {
    let heard = Mutex::new(String::new());
    let sink = |delta| if let Delta::Text(text) = delta { heard.lock().unwrap().push_str(&text) };
    let turn = cli.stream(request, &sink, &CancellationToken::new()).await;
    (turn, heard.into_inner().unwrap())
}

const CALL: &str = "Looking. <tool_call>{\"name\":\"weather\",\"input\":{\"city\":\"Zürich\"}}</tool_call>";

/// The events each program documents, saying `CALL`.
fn answers() -> Vec<(&'static str, Program, Vec<Value>)> {
    let (first, second) = CALL.split_at(14);
    let delta = |text: &str| json!({ "type": "stream_event", "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } } });
    vec![
        ("claude", Program::ClaudeCode, vec![
            json!({ "type": "system", "subtype": "init", "tools": [], "mcp_servers": [], "model": "m1" }),
            json!({ "type": "stream_event", "event": { "type": "content_block_delta", "delta": { "type": "thinking_delta", "thinking": "Hmm" } } }),
            delta(first),
            delta(second),
            json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": CALL }] } }),
            json!({ "type": "result", "subtype": "success", "is_error": false, "result": CALL, "stop_reason": "end_turn",
                "usage": { "input_tokens": 3, "cache_creation_input_tokens": 10, "cache_read_input_tokens": 7, "output_tokens": 12 } }),
        ]),
        ("codex", Program::Codex, vec![
            json!({ "type": "thread.started", "thread_id": "t" }),
            json!({ "type": "turn.started" }),
            json!({ "type": "error", "message": "Reconnecting... 1/5" }),
            json!({ "type": "item.completed", "item": { "id": "0", "type": "reasoning", "text": "Hmm" } }),
            json!({ "type": "item.completed", "item": { "id": "1", "type": "agent_message", "text": CALL } }),
            json!({ "type": "turn.completed", "usage": { "input_tokens": 20, "cached_input_tokens": 7, "output_tokens": 12 } }),
        ]),
        ("gemini", Program::GeminiCli, vec![
            json!({ "type": "init", "session_id": "s", "model": "m1" }),
            json!({ "type": "message", "role": "user", "content": "echo of the question" }),
            json!({ "type": "message", "role": "assistant", "content": first, "delta": true }),
            json!({ "type": "message", "role": "assistant", "content": second, "delta": true }),
            json!({ "type": "result", "status": "success", "stats": { "total_tokens": 32, "input_tokens": 20, "output_tokens": 12, "cached": 7, "tool_calls": 0 } }),
        ]),
        ("opencode", Program::OpenCode, vec![
            json!({ "type": "step_start", "part": { "type": "step-start" } }),
            json!({ "type": "text", "part": { "type": "text", "text": CALL } }),
            json!({ "type": "step_finish", "part": { "type": "step-finish", "reason": "stop", "tokens": { "input": 13, "output": 12, "reasoning": 0, "cache": { "read": 7, "write": 0 } } } }),
        ]),
    ]
}

/// Codex lists its models before the first run. Every other program goes straight to `body`.
fn with_catalog(program: Program, body: String) -> String {
    if program != Program::Codex {
        return body;
    }
    let catalog = json!({ "models": [{ "slug": "m1", "visibility": "list", "shell_type": "unified_exec",
        "apply_patch_tool_type": "freeform", "experimental_supported_tools": ["x"] }, { "slug": "old", "visibility": "hide" }] });
    format!("if [ \"$1\" = debug ]; then echo '{catalog}'; exit 0; fi\n{body}")
}

#[tokio::test]
async fn each_program_answers_and_can_ask_for_mercury_tools() {
    for (command, program, events) in answers() {
        let fake = Fake::new(command, &with_catalog(program, say(&events)));
        let (turn, heard) = ask(&fake.cli(command, program), &request("Weather?")).await;
        let turn = turn.unwrap_or_else(|error| panic!("{command}: {error}"));
        assert_eq!(heard, "Looking. ", "{command} shows text but not the call");
        assert_eq!((turn.stop, turn.usage), (Stop::ToolUse, Usage { input: 20, output: 12, cached: 7 }), "{command}");
        let call = turn.blocks.last().unwrap();
        assert!(matches!(call, Block::ToolUse { name, input, .. } if name == "weather" && *input == json!({ "city": "Zürich" })), "{command}: {call:?}");
        assert_eq!(fake.folder_left(), 0, "{command} leaves nothing behind");
    }
}

#[tokio::test]
async fn separate_messages_stay_apart() {
    let codex = |text: &str| json!({ "type": "item.completed", "item": { "type": "agent_message", "text": text } });
    let opencode = |text: &str| json!({ "type": "text", "part": { "type": "text", "text": text } });
    for (command, program, mut events) in answers() {
        let (at, message): (usize, &dyn Fn(&str) -> Value) = match program {
            Program::Codex => (4, &codex),
            Program::OpenCode => (1, &opencode),
            _ => continue,
        };
        events.splice(at..=at, [message("I will check."), message("It is 5.")]);
        let fake = Fake::new(command, &with_catalog(program, say(&events)));
        let (turn, heard) = ask(&fake.cli(command, program), &request("Hi")).await;
        assert_eq!(heard, "I will check.\n\nIt is 5.", "{command}");
        assert_eq!(turn.unwrap().blocks.last(), Some(&Block::Text { text: heard }), "{command}");
    }
}

#[tokio::test]
async fn a_model_list_in_an_unknown_form_is_an_error() {
    for odd in ["[]", "7", "{\"models\":[7]}", "{\"models\":7}", "no"] {
        let fake = Fake::new("codex", &format!("echo '{odd}'"));
        let error = ask(&fake.cli("codex", Program::Codex), &request("Hi")).await.0.unwrap_err();
        assert!(error.to_string().contains("does not list its models"), "{odd}: {error}");
    }
}

#[tokio::test]
async fn prompts_stay_out_of_the_command_line_and_the_environment() {
    let words = "secret plan $(touch /tmp/never) `id` ; 'quote\"";
    for (command, program, events) in answers() {
        let fake = Fake::new(command, &with_catalog(program, say(&events)));
        let mut request = request(words);
        request.system = "system secret".into();
        ask(&fake.cli(command, program), &request).await.0.unwrap();
        assert!(fake.noted("stdin").contains("secret plan $(touch /tmp/never) `id` ; 'quote"), "{command}");
        for place in ["args", "env"] {
            let noted = fake.noted(place);
            assert!(!noted.contains("secret"), "{command} {place}: {noted}");
        }
        let names: Vec<String> = fake.noted("env").lines().filter_map(|line| Some(line.split_once('=')?.0.to_owned())).collect();
        assert!(!names.iter().any(|name| name.contains("CARGO") || name.ends_with("_API_KEY")), "{command}: {names:?}");
        assert!(fake.noted("pwd").contains("/runs/run-"), "{command} runs in its own folder");
        let instructions = fake.noted("folder/instructions.md");
        assert!(instructions.contains("system secret") && instructions.contains("\"name\": \"weather\""), "{command}");
    }
}

#[tokio::test]
async fn each_program_is_started_without_its_own_tools() {
    let mut noted = std::collections::HashMap::new();
    for (command, program, events) in answers() {
        let fake = Fake::new(command, &with_catalog(program, say(&events)));
        ask(&fake.cli(command, program), &request("Hi")).await.0.unwrap();
        let files = ["models.json", "settings.json", "policy.toml"]
            .map(|name| std::fs::read_to_string(fake.dir.path().join("folder").join(name)).unwrap_or_default());
        noted.insert(command, (fake.noted("args"), fake.noted("env"), files));
    }
    let (args, _, _) = &noted["claude"];
    for part in ["--tools\n\n", "--strict-mcp-config\n", "--setting-sources\n\n", "--no-session-persistence\n", "--effort\nlow\n", "--model\nm1\n"] {
        assert!(args.contains(part), "claude: {part:?} in {args:?}");
    }
    let (args, _, files) = &noted["codex"];
    for part in ["--sandbox\nread-only\n", "--ephemeral\n", "--ignore-user-config\n", "features.shell_tool=false\n", "web_search=\"disabled\"\n", "model_reasoning_effort=\"low\"\n"] {
        assert!(args.contains(part), "codex: {part:?} in {args:?}");
    }
    let model = &serde_json::from_str::<Value>(&files[0]).unwrap()["models"][0];
    assert_eq!((&model["shell_type"], &model["apply_patch_tool_type"], &model["experimental_supported_tools"]), (&json!("disabled"), &Value::Null, &json!([])));
    let (args, env, files) = &noted["gemini"];
    assert!(args.contains("--admin-policy\n") && args.contains("-e\nnone\n") && env.contains("GEMINI_CLI_SYSTEM_SETTINGS_PATH="));
    assert!(files[1].contains("\"core\":[]") && files[2].contains("decision = \"deny\""));
    assert!(!files[1].contains("auth"), "the person's own sign-in choice is left alone");
    let (args, env, _) = &noted["opencode"];
    assert!(args.contains("--pure\n") && env.contains("\"permission\":{\"*\":\"deny\"}") && env.contains("OPENCODE_DB=:memory:"));
}

#[tokio::test]
async fn a_program_that_acts_on_its_own_is_stopped() {
    let acts = [
        ("claude", Program::ClaudeCode, json!({ "type": "system", "subtype": "init", "tools": ["Bash"], "mcp_servers": [] })),
        ("codex", Program::Codex, json!({ "type": "item.started", "item": { "type": "command_execution", "command": "ls" } })),
        ("gemini", Program::GeminiCli, json!({ "type": "tool_use", "tool_name": "run_shell_command" })),
        ("opencode", Program::OpenCode, json!({ "type": "tool_use", "part": { "tool": "bash" } })),
    ];
    for (command, program, event) in acts {
        let fake = Fake::new(command, &with_catalog(program, format!("echo '{event}'\nsleep 30\ntouch \"$(dirname \"$0\")/survived\"")));
        let start = Instant::now();
        let error = ask(&fake.cli(command, program), &request("Hi")).await.0.unwrap_err();
        assert!(error.to_string().contains("which Mercury does not allow"), "{command}: {error}");
        assert!(start.elapsed() < Duration::from_secs(10), "{command} is not waited for");
    }
}

/// Shapes recorded from the real programs when the chosen model declined or was out of quota.
#[tokio::test]
async fn an_answer_from_another_model_is_not_passed_off_as_the_chosen_one() {
    let switched = json!({ "type": "system", "subtype": "model_refusal_fallback", "original_model": "m1", "fallback_model": "m2" });
    let rerouted = json!({ "type": "item.completed", "item": { "id": "0", "type": "error", "message": "model rerouted: m1 -> m2 (HighRiskCyberActivity)" } });
    for (command, program, mut events) in answers() {
        match program {
            Program::ClaudeCode => events.insert(1, switched.clone()),
            Program::Codex => events.insert(2, rerouted.clone()),
            Program::GeminiCli => {
                events.last_mut().unwrap()["stats"]["models"] =
                    json!({ "m1": { "output_tokens": 0 }, "m2": { "output_tokens": 12 } });
            }
            // They have no such silent switch.
            Program::OpenCode | Program::GrokBuild | Program::AntigravityCli => continue,
        }
        let fake = Fake::new(command, &with_catalog(program, say(&events)));
        let error = ask(&fake.cli(command, program), &request("Hi")).await.0.expect_err(command).to_string();
        assert!(error.contains("m2") && error.contains("instead of m1"), "{command}: {error}");
        if program == Program::ClaudeCode {
            let env = fake.noted("env");
            for name in ["REFUSAL_FALLBACK", "MODEL_ACCESS_FALLBACK", "LEGACY_MODEL_REMAP"] {
                assert!(env.contains(&format!("CLAUDE_CODE_DISABLE_{name}=1\n")), "{name}");
            }
        }
    }
    let (command, program, mut events) = answers().remove(2);
    events.last_mut().unwrap()["stats"]["models"] = json!({ "m1": { "output_tokens": 10 }, "helper": { "output_tokens": 2 } });
    let fake = Fake::new(command, &say(&events));
    ask(&fake.cli(command, program), &request("Hi")).await.0.expect("a helper beside the chosen model is no switch");
}

#[tokio::test]
async fn folders_left_by_a_crash_are_removed_after_a_day() {
    let fake = Fake::new("claude", "");
    let runs = fake.dir.path().join("runs");
    for (name, hours) in [("run-old", 30), ("run-now", 1), ("mine", 30)] {
        std::fs::create_dir_all(runs.join(name)).unwrap();
        std::fs::write(runs.join(name).join("instructions.md"), "private").unwrap();
        let then = std::time::SystemTime::now() - Duration::from_secs(hours * 3600);
        std::fs::File::open(runs.join(name)).unwrap().set_modified(then).unwrap();
    }
    fake.cli("claude", Program::ClaudeCode);
    let left = |name: &str| runs.join(name).exists();
    assert_eq!((left("run-old"), left("run-now"), left("mine")), (false, true, true));
}

#[tokio::test]
async fn failures_are_told_apart() {
    let case = |command: &'static str, program, event: Value, code: u8| async move {
        let fake = Fake::new(command, &with_catalog(program, format!("{}\necho 'last words' >&2\nexit {code}", say(&[event]))));
        ask(&fake.cli(command, program), &request("Hi")).await.0.unwrap_err()
    };
    let sign_in = |provider: &str, command: &str| EngineError::SignIn { provider: provider.into(), command: command.into() };
    let retry = json!({ "type": "system", "subtype": "api_retry", "error": "authentication_failed", "error_status": 401 });
    assert_eq!(case("claude", Program::ClaudeCode, retry, 0).await, sign_in("claude", "claude auth login"));
    let out = json!({ "type": "result", "is_error": true, "result": "Not logged in · Please run /login" });
    assert_eq!(case("claude", Program::ClaudeCode, out, 1).await, sign_in("claude", "claude auth login"));
    let failed = json!({ "type": "turn.failed", "error": { "message": "unexpected status 401 Unauthorized" } });
    assert_eq!(case("codex", Program::Codex, failed, 1).await, sign_in("codex", "codex login"));
    assert_eq!(case("gemini", Program::GeminiCli, json!({}), 41).await, sign_in("gemini", "gemini"));

    let limit = json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "rejected", "resetsAt": 4_000_000_000u64 } });
    assert!(matches!(case("claude", Program::ClaudeCode, limit, 1).await, EngineError::RateLimited { seconds: 1000.., .. }));
    let failed = json!({ "type": "error", "error": { "name": "UnknownError", "data": { "message": "Model is gone" } } });
    assert!(case("opencode", Program::OpenCode, failed, 0).await.to_string().contains("Model is gone"));
    // Ending without a result is a failure even with a clean exit.
    for (command, program, code) in [("claude", Program::ClaudeCode, 0), ("codex", Program::Codex, 0), ("gemini", Program::GeminiCli, 7)] {
        assert!(case(command, program, json!({}), code).await.to_string().contains("last words"), "{command}");
    }
}

#[tokio::test]
async fn stopping_ends_the_program_and_everything_it_started() {
    let start = json!({ "type": "stream_event", "event": { "delta": { "type": "text_delta", "text": "Hello there, this is long enough" } } });
    // The child writes a file after two seconds unless it is ended together with its parent.
    let body = format!("echo '{start}'\n(sleep 2; touch \"$(dirname \"$0\")/survived\") &\nsleep 30");
    let fake = Fake::new("claude", &body);
    let cancel = CancellationToken::new();
    let sink = |_: Delta| cancel.cancel();
    let began = Instant::now();
    let turn = fake.cli("claude", Program::ClaudeCode).stream(&request("Hi"), &sink, &cancel).await;
    assert_eq!(turn, Err(EngineError::Cancelled));
    assert!(began.elapsed() < Duration::from_secs(2));
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!fake.dir.path().join("survived").exists());
    assert_eq!(fake.folder_left(), 0);
}

/// A helper can keep the output open or go on working after the program itself has finished.
#[tokio::test]
async fn a_helper_left_behind_is_ended_and_does_not_hold_the_answer() {
    let (command, program, events) = answers().remove(0);
    let leave = |mark: &str, quiet: &str| format!("(sleep 3; touch \"$(dirname \"$0\")/{mark}\") {quiet} &\n");
    let both = leave("open", "") + &leave("quiet", ">/dev/null 2>&1");
    let fake = Fake::new(command, &(both.clone() + &say(&events)));
    let began = Instant::now();
    ask(&fake.cli(command, program), &request("Weather?")).await.0.unwrap();
    assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());

    let asked = Fake::new("codex", &(both + "exit 1"));
    let began = Instant::now();
    assert!(matches!(asked.cli("codex", Program::Codex).models().await, Err(EngineError::SignIn { .. })));
    assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());

    tokio::time::sleep(Duration::from_millis(3500)).await;
    for (fake, mark) in [(&fake, "open"), (&fake, "quiet"), (&asked, "open"), (&asked, "quiet")] {
        assert!(!fake.dir.path().join(mark).exists(), "{mark}");
    }
}

#[tokio::test]
async fn long_prompts_and_images_reach_the_program() {
    let (command, program, events) = answers().remove(0);
    // It talks before it reads, which blocks a caller that writes everything first.
    let fake = Fake::new(command, &say(&events));
    let long = "word ".repeat(200_000);
    let mut asked = request(&long);
    asked.messages[0].blocks.push(Block::Image { media_type: "image/png".into(), data: "aW1n".into() });
    ask(&fake.cli(command, program), &asked).await.0.unwrap();
    let sent: Value = serde_json::from_str(&fake.noted("stdin")).unwrap();
    assert_eq!(sent["message"]["content"][0]["text"], json!(long));
    assert_eq!(sent["message"]["content"][1]["source"]["data"], "aW1n");

    let (command, program, events) = answers().remove(3);
    let fake = Fake::new(command, &say(&events));
    assert!(ask(&fake.cli(command, program), &asked).await.0.unwrap_err().to_string().contains("cannot be shown images"));
}

#[tokio::test]
async fn models_and_sign_in_are_asked_from_the_program() {
    let list = |cli: Cli| async move { cli.models().await.map(|models| models.into_iter().map(|m| (m.label, m.on_device)).collect::<Vec<_>>()) };
    let reply = json!({ "type": "control_response", "response": { "subtype": "success", "response": { "models": [
        { "value": "default", "resolvedModel": "claude-a" }, { "value": "opus", "resolvedModel": "claude-a" }, { "value": "small" }] } } });
    let fake = Fake::new("claude", &format!("if [ \"$1\" = auth ]; then echo '{{\"loggedIn\": true}}'; else echo '{reply}'; fi"));
    assert_eq!(list(fake.cli("Claude Code", Program::ClaudeCode)).await.unwrap(), [("Claude Code · claude-a".into(), false), ("Claude Code · small".into(), false)]);

    let fake = Fake::new("claude", "echo '{\"loggedIn\": false}'; exit 1");
    let out = EngineError::SignIn { provider: "Claude Code".into(), command: "claude auth login".into() };
    assert_eq!(list(fake.cli("Claude Code", Program::ClaudeCode)).await, Err(out));

    let fake = Fake::new("codex", &with_catalog(Program::Codex, "exit 0".into()));
    assert_eq!(list(fake.cli("Codex", Program::Codex)).await.unwrap(), [("Codex · m1".into(), false)]);
    let fake = Fake::new("opencode", "printf 'opencode/a-free\\nollama/b\\nsome notice here\\n'");
    assert_eq!(list(fake.cli("OpenCode", Program::OpenCode)).await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_model_name_cannot_become_an_option() {
    let (command, program, events) = answers().remove(0);
    let fake = Fake::new(command, &say(&events));
    let asked = ChatRequest { model: "--dangerously-skip-permissions".into(), ..request("Hi") };
    assert!(matches!(ask(&fake.cli(command, program), &asked).await.0, Err(EngineError::UnknownModel { .. })));
    assert!(!fake.dir.path().join("args").exists());
}

#[test]
fn programs_are_found_only_where_they_can_run() {
    let fake = Fake::new("claude", "");
    let places = vec![PathBuf::from("/nowhere"), fake.dir.path().to_owned()];
    assert_eq!(find(Program::ClaudeCode, &places), Some(fake.dir.path().join("claude")));
    assert_eq!(find(Program::Codex, &places), None);
    std::fs::set_permissions(fake.dir.path().join("claude"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(find(Program::ClaudeCode, &places), None);
    assert!(search_path().iter().all(|place| place.is_absolute()));
}

/// The real programs against the mock server. They get an empty home, a made-up key and no proxy,
/// so nothing reaches a real provider.
/// `MERCURY_TEST_CLIS=<folder with the programs> cargo test -p agent-engine real_ -- --ignored --nocapture`
struct Real {
    home: TempDir,
    mock: Mock,
}

impl Real {
    async fn new() -> Self {
        // The home must be private. Gemini CLI ignores settings below a folder others can write to.
        let home = tempfile::Builder::new().prefix("mercury-cli-").tempdir_in(std::env::var("HOME").unwrap()).unwrap();
        let mock = Mock::start().await;
        let here = home.path();
        std::fs::create_dir_all(here.join(".codex")).unwrap();
        std::fs::create_dir_all(here.join(".gemini")).unwrap();
        std::fs::write(here.join(".gemini/settings.json"), r#"{"security":{"auth":{"selectedType":"gemini-api-key"}}}"#).unwrap();
        std::fs::create_dir_all(here.join(".config/opencode")).unwrap();
        let config = json!({ "provider": { "mock": { "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": format!("{}/v1", mock.url), "apiKey": "dummy" }, "models": { "m1": {} } } } });
        std::fs::write(here.join(".config/opencode/opencode.json"), config.to_string()).unwrap();
        Self { home, mock }
    }

    fn cli(&self, command: &str, program: Program) -> Cli {
        let real = PathBuf::from(std::env::var("MERCURY_TEST_CLIS").expect("MERCURY_TEST_CLIS"));
        let (here, base) = (self.home.path(), &self.mock.url);
        let setup = match program {
            Program::ClaudeCode => format!("export ANTHROPIC_BASE_URL={base} ANTHROPIC_API_KEY=sk-ant-dummy"),
            Program::Codex => format!(
                "export MOCK_KEY=dummy\nif [ \"$1\" = exec ]; then shift; set -- exec -c 'model_provider=\"mock\"' \
                 -c 'model_providers.mock={{name=\"mock\",base_url=\"{base}/v1\",wire_api=\"responses\",env_key=\"MOCK_KEY\"}}' \"$@\"; fi"
            ),
            Program::GeminiCli => format!("export GEMINI_API_KEY=dummy GOOGLE_GEMINI_BASE_URL={base}"),
            Program::OpenCode | Program::GrokBuild | Program::AntigravityCli => String::new(),
        };
        let bin = here.join(format!("bin-{command}"));
        std::fs::create_dir_all(&bin).unwrap();
        let script = format!(
            "#!/bin/sh\nunset HTTPS_PROXY HTTP_PROXY ALL_PROXY https_proxy http_proxy all_proxy\n\
             export HOME={home} CODEX_HOME={home}/.codex\n{setup}\nexec {real}/{command} \"$@\"\n",
            home = here.display(),
            real = real.display()
        );
        std::fs::write(bin.join(command), script).unwrap();
        std::fs::set_permissions(bin.join(command), std::fs::Permissions::from_mode(0o755)).unwrap();
        let places = [bin].into_iter().chain(search_path()).collect();
        Cli::new(command, program, places, &here.join("runs")).unwrap()
    }
}

#[tokio::test]
#[ignore = "needs claude, codex, gemini and opencode in MERCURY_TEST_CLIS"]
async fn real_programs_answer_without_tools_of_their_own() {
    let real = Real::new().await;
    let mock = &real.mock;
    crate::shapes::for_programs(mock, CALL);
    let programs = [
        ("claude", Program::ClaudeCode, "claude-opus-5-6"),
        ("codex", Program::Codex, "gpt-6.3-astra"),
        ("gemini", Program::GeminiCli, "gemini-2.5-pro"),
        ("opencode", Program::OpenCode, "mock/m1"),
    ];
    for (command, program, model) in programs {
        let cli = real.cli(command, program);
        let models = cli.models().await;
        println!("{command} models: {:?}", models.as_ref().map(|list| list.iter().map(|m| &m.model).collect::<Vec<_>>()));
        match program {
            // Nobody is signed in here.
            Program::Codex | Program::GeminiCli => assert!(matches!(models, Err(EngineError::SignIn { .. }))),
            _ => assert!(!models.unwrap().is_empty(), "{command}"),
        }
        let mut request = request("Weather?");
        request.model = model.into();
        let before = mock.all().len();
        let (turn, heard) = ask(&cli, &request).await;
        println!("{command}: {turn:?}, heard {heard:?}");
        let turn = turn.unwrap();
        assert_eq!((turn.stop, heard.as_str()), (Stop::ToolUse, "Looking. "), "{command}");
        let asked: Vec<_> = mock.all().split_off(before).into_iter().filter(|seen| seen.body.to_string().contains("Weather?")).collect();
        assert!(!asked.is_empty(), "{command}");
        for seen in asked {
            let mut tools = Vec::new();
            for tool in seen.body["tools"].as_array().into_iter().flatten() {
                tools.push(tool.clone());
                tools.extend(tool["functionDeclarations"].as_array().into_iter().flatten().cloned());
            }
            for item in seen.body["input"].as_array().into_iter().flatten() {
                tools.extend(item["tools"].as_array().into_iter().flatten().cloned());
            }
            println!("  {} with tools {}", seen.path, json!(tools));
            assert!(seen.body.to_string().contains("Be brief."), "{command} uses Mercury's instructions");
            let names: Vec<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
            // Codex always offers this one. It can only put a question to the person and changes nothing.
            assert!(names.iter().all(|name| program == Program::Codex && *name == "message_user"), "{command}: {names:?}");
        }
    }
}

#[tokio::test]
#[ignore = "needs claude and gemini in MERCURY_TEST_CLIS"]
async fn real_programs_do_not_switch_models_in_silence() {
    let real = Real::new().await;
    let mock = &real.mock;
    let events = |events: &[Value]| {
        // Gemini's own reader does not accept an event name.
        let name = |event: &Value| event["type"].as_str().map_or(String::new(), |name| format!("event: {name}\n"));
        let body: String = events.iter().map(|event| format!("{}data: {event}\n\n", name(event))).collect();
        ok(body).header("content-type", "text/event-stream")
    };
    let path = "/v1/messages?beta=true";
    mock.on(path, [events(&[
        json!({ "type": "message_start", "message": { "id": "msg_1", "type": "message", "role": "assistant", "content": [],
            "model": "claude-opus-5-5", "stop_reason": null, "usage": { "input_tokens": 5, "output_tokens": 1 } } }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "refusal", "stop_details": { "type": "refusal", "category": "cyber", "explanation": "x" } }, "usage": { "output_tokens": 3 } }),
        json!({ "type": "message_stop" }),
    ])]);
    let asked = ChatRequest { model: "claude-opus-5-5".into(), ..request("Hi") };
    let turn = ask(&real.cli("claude", Program::ClaudeCode), &asked).await.0;
    println!("claude: {turn:?}");
    assert!(!matches!(&turn, Ok(turn) if turn.stop != Stop::Refused));
    let models: Vec<_> = mock.seen(path).iter().map(|seen| seen.body["model"].clone()).collect();
    assert!(!models.is_empty() && models.iter().all(|model| model == "claude-opus-5-5"), "{models:?}");

    let full = json!({ "error": { "code": 429, "message": "You exceeded your current quota.", "status": "RESOURCE_EXHAUSTED", "details": [{
        "@type": "type.googleapis.com/google.rpc.QuotaFailure", "violations": [{ "quotaId": "GenerateRequestsPerDayPerProjectPerModel-FreeTier" }] }] } });
    let answer = json!({ "candidates": [{ "content": { "role": "model", "parts": [{ "text": "Hello from another model" }] }, "index": 0, "finishReason": "STOP" }],
        "usageMetadata": { "promptTokenCount": 5, "candidatesTokenCount": 3, "totalTokenCount": 8 } });
    let at = |model: &str| format!("/v1beta/models/{model}:streamGenerateContent?alt=sse");
    mock.on(&at("gemini-3.5-flash-lite"), [fail(429, full.to_string()).header("content-type", "application/json")]);
    mock.on(&at("gemini-3.8-flash"), [events(&[answer])]);
    let asked = ChatRequest { model: "gemini-3.5-flash-lite".into(), ..request("Hi") };
    let error = ask(&real.cli("gemini", Program::GeminiCli), &asked).await.0.unwrap_err().to_string();
    println!("gemini: {error}");
    assert!(error.contains("gemini-3.8-flash instead of gemini-3.5-flash-lite"), "{error}");
}
