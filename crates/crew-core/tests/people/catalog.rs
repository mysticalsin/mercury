use std::collections::HashSet;

use crew_core::catalog::{CATALOG, SKILLS, SPECIALISTS, is_app, specialist_named};

#[test]
fn every_listed_agent_can_be_added_by_name() {
    assert_eq!((SPECIALISTS.len(), CATALOG["teams"].as_array().unwrap().len()), (15, 6));
    let names: HashSet<_> = SPECIALISTS.iter().map(|spec| &spec.name).collect();
    assert_eq!(names.len(), 15);
    for spec in SPECIALISTS.iter() {
        assert_eq!(specialist_named(&spec.name).unwrap().title, spec.title);
        assert!(spec.apps.iter().all(|a| is_app(a)), "{}", spec.name);
        assert!(CATALOG["faces"].as_array().unwrap().iter().any(|face| *face == *spec.face), "{}", spec.name);
    }
    assert!(!is_app("Unlisted") && specialist_named("Unlisted").is_none());
}

#[test]
fn the_ready_made_agents_teams_and_playbooks_are_the_ones_the_ledger_names() {
    let agents: Vec<&str> = SPECIALISTS.iter().map(|spec| spec.name.as_str()).collect();
    assert_eq!(
        agents,
        [
            "Meeting prep", "Research partner", "Company writer", "Security review", "Launch desk", "Pricing desk",
            "Collections", "Bookkeeper", "Ops runner", "Recruiter", "Customer success", "Inbox triage",
            "Weekly numbers", "Bug triage", "Social",
        ]
    );
    let teams: Vec<&str> = CATALOG["teams"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        teams,
        ["Sales team", "Content studio", "Finance team", "Customer support", "Recruiting", "Investor updates"]
    );
    let playbooks: Vec<&str> = SKILLS.iter().map(|skill| skill.name).collect();
    assert_eq!(
        playbooks,
        [
            "Revenue report", "Investor update", "Pipeline review", "Cash position brief", "Calendar prep",
            "Customer health check", "LinkedIn post", "sales-outreach", "content-marketing", "deep-research-digest",
            "competitor-analysis", "inbox-triage", "x-post", "x-article", "refresh-active-page", "Meeting preparation",
            "Decision record", "Weekly review", "Customer reply", "Social post", "Sales follow-up",
            "Hiring scorecard", "Project status", "Contract questions", "Meeting notes",
        ]
    );
}

/// Each built-in skill is more than a sentence: when it fits, its steps, its checks and its limits.
#[test]
fn every_built_in_skill_says_when_how_and_what_never() {
    for skill in SKILLS {
        assert!(!skill.when.is_empty() && !skill.tools.is_empty(), "{}", skill.name);
        for part in ["Steps:\n1. ", "\nCheck before answering:\n- ", "\nNever:\n- "] {
            assert!(skill.instructions.contains(part), "{} lacks {part:?}", skill.name);
        }
    }
}
