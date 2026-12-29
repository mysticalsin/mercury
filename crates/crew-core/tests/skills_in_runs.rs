//! What a model is told about an agent's skills and missing apps, and opening a skill by itself.

use crate::jobs_base;

use agent_engine::{Block, ChatRequest, Stop, Turn, Usage};
use crew_core::catalog;
use jobs_base::{Crew, FIXTURE, Reply};
use serde_json::{Value, json};

fn uses(name: &str, input: Value) -> Reply {
    Reply::Turn(Turn {
        blocks: vec![Block::ToolUse { id: "call-1".into(), name: name.into(), input }],
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    })
}

fn requests(c: &Crew) -> Vec<ChatRequest> {
    c.script.requests.lock().unwrap().clone()
}

#[test]
fn an_agent_opens_its_own_switched_on_skill_and_the_reply_says_so() {
    let c = Crew::new();
    c.act("skill.set", json!({"key": "Project status", "enabled": true, "previous": false})).unwrap();
    c.change(&c.lead, json!({"model": FIXTURE, "skills": ["Project status"]}));
    let replies = vec![uses("use_skill", json!({"name": "project status"})), Reply::Text("On track.")];
    c.script.replies.lock().unwrap().extend(replies);
    let job = c.settle(&c.send("Where does the launch stand?"));
    assert_eq!(job.text("status"), "completed");
    assert_eq!(job.strings("usedSkills"), ["Project status"]);
    let asked = requests(&c);
    let tool = asked[0].tools.iter().find(|tool| tool.name == "use_skill").expect("offered");
    let when = catalog::skill("Project status").unwrap().when;
    assert!(tool.description.contains(&format!("Project status: {when}")), "{}", tool.description);
    assert!(!tool.description.contains("Say on track"), "only the name and when to use it are listed");
    let Some(Block::ToolResult { content, .. }) = asked[1].messages.last().unwrap().blocks.first() else {
        panic!("no result")
    };
    assert!(content.contains("Say on track, at risk or late"), "{content}");
    let names = |r: &ChatRequest| r.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&asked[0]), names(&asked[1]), "a skill never adds a tool");
}

#[test]
fn without_a_switched_on_skill_there_is_no_skill_tool() {
    let c = Crew::new();
    c.change(&c.lead, json!({"model": FIXTURE}));
    c.settle(&c.send("Hello there"));
    assert!(requests(&c)[0].tools.iter().all(|tool| tool.name != "use_skill"));
}

#[test]
fn the_model_is_told_which_apps_of_its_job_are_not_connected() {
    let c = Crew::new();
    let role = json!({"name": "Poster", "purpose": "Post updates", "origin": "Instructions",
        "instructions": "Write the update.", "apps": ["Slack"]});
    let record = c.act("agent.import", json!({"roles": [role]})).unwrap();
    let agent = c.load(record["roles"][0]["agent"].as_str().unwrap());
    c.change(&agent, json!({"model": FIXTURE}));
    let thread = c.items("thread").into_iter().find(|t| t.text("target") == agent.id).unwrap();
    c.settle(&c.send_with("What was said this morning?", json!({"thread": thread.id})));
    let system = requests(&c)[0].system.clone();
    assert!(system.contains("not connected for you: Slack."), "{system}");
    assert!(system.contains("Never guess"), "{system}");
}
