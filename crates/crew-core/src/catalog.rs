//! Agents, teams, skills and apps a person can add. Labels and summaries are the owner's text.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const AREAS: &[&str] = &["Business", "Customers", "People", "Voice", "Playbooks", "Learnings"];
pub const KINDS: &[&str] = &["Pages", "Images", "Video", "Audio", "Documents", "Text and code", "Other"];
pub const FACES: &[&str] = &[
    "orbit", "calendar", "search", "pen", "shield", "megaphone", "tag", "receipt", "calculator", "clipboard", "badge",
    "heart", "inbox", "chart", "bug", "camera", "bank", "bubble", "cup", "page", "plane", "star",
];

/// A working time offered with a job. It is added paused and starts only on a yes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Time {
    pub name: String,
    pub at: String,
    /// Monday is 0. Empty for a monthly time.
    pub days: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_day: Option<i64>,
    /// What a model is asked, and the local command that does the same without one.
    pub prompt: String,
    pub local: String,
}

/// How a job is done, from `data/roles.json`.
#[derive(Default, Deserialize)]
struct Role {
    #[serde(default)]
    title: String,
    #[serde(default)]
    purpose: String,
    #[serde(default)]
    apps: Vec<String>,
    job: String,
    rules: Vec<String>,
    stops: Vec<String>,
    #[serde(default)]
    write: Vec<String>,
    #[serde(default)]
    time: Option<Time>,
}

static ROLES: LazyLock<BTreeMap<String, Role>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/roles.json")).expect("roles"));

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Specialist {
    pub name: String,
    pub group: String,
    pub face: String,
    pub title: String,
    pub purpose: String,
    pub apps: Vec<String>,
    pub task: String,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub rules: Vec<String>,
    /// Moments where the agent stops for a yes.
    #[serde(default)]
    pub stops: Vec<String>,
    /// Apps it may change, each change with a yes. It only reads the others.
    #[serde(default)]
    pub write: Vec<String>,
    #[serde(default)]
    pub time: Option<Time>,
}

fn split(list: &str) -> Vec<String> {
    list.split(',').filter(|s| !s.is_empty()).map(String::from).collect()
}

fn specialist([name, group, face, title, purpose, apps, task]: [&str; 7]) -> Specialist {
    let mut found = Specialist {
        name: name.into(),
        group: group.into(),
        face: face.into(),
        title: title.into(),
        purpose: purpose.into(),
        apps: split(apps),
        task: task.into(),
        ..Specialist::default()
    };
    if let Some(role) = ROLES.get(name) {
        found.job.clone_from(&role.job);
        found.rules.clone_from(&role.rules);
        found.stops.clone_from(&role.stops);
        found.write.clone_from(&role.write);
        found.time.clone_from(&role.time);
    }
    found
}

pub static LEAD: LazyLock<Specialist> = LazyLock::new(|| {
    specialist([
        "Mercury",
        "Operations",
        "orbit",
        "Chief of staff",
        "Organizes your work, searches the Brain and delegates to your agents.",
        "",
        "brief",
    ])
});

pub static SPECIALISTS: LazyLock<Vec<Specialist>> = LazyLock::new(|| {
    [
        [
            "Meeting prep",
            "Operations",
            "calendar",
            "Meeting planner",
            "Collects background and questions for your next conversation.",
            "Google Calendar,Gmail,HubSpot",
            "brief",
        ],
        [
            "Research partner",
            "Sales and growth",
            "search",
            "Research analyst",
            "Researches open questions in the files and knowledge you share, then assembles a brief with sources for review.",
            "",
            "brief",
        ],
        [
            "Company writer",
            "Making things",
            "pen",
            "Writer",
            "Drafts in your company’s voice using the examples and knowledge you’ve shared.",
            "",
            "draft",
        ],
        [
            "Security review",
            "Engineering and data",
            "shield",
            "Questionnaire specialist",
            "Finds approved company answers for customer questionnaires.",
            "Notion,Gmail",
            "brief",
        ],
        [
            "Launch desk",
            "Sales and growth",
            "megaphone",
            "Launch planner",
            "Organizes release notes and announcement drafts.",
            "Slack,Notion",
            "draft",
        ],
        [
            "Pricing desk",
            "Sales and growth",
            "tag",
            "Pricing analyst",
            "Checks discounts and prices against the agreed terms.",
            "HubSpot",
            "brief",
        ],
        [
            "Collections",
            "Money",
            "receipt",
            "Collections specialist",
            "Prepares reminders for invoices that are past due.",
            "Stripe,Gmail",
            "draft",
        ],
        [
            "Bookkeeper",
            "Money",
            "calculator",
            "Bookkeeper",
            "Organizes payments and adjustments for the monthly close.",
            "Stripe",
            "brief",
        ],
        [
            "Ops runner",
            "Operations",
            "clipboard",
            "Operations coordinator",
            "Extracts follow-ups from meeting notes.",
            "Linear,Slack",
            "actions",
        ],
        [
            "Recruiter",
            "People and support",
            "badge",
            "Recruiting coordinator",
            "Organizes interview notes and candidate follow-ups.",
            "Gmail,Google Calendar",
            "brief",
        ],
        [
            "Customer success",
            "People and support",
            "heart",
            "Account partner",
            "Reviews account history and flags risks to a renewal.",
            "HubSpot,Gmail",
            "brief",
        ],
        [
            "Inbox triage",
            "People and support",
            "inbox",
            "Inbox assistant",
            "Groups mail by urgency and prepares replies.",
            "Gmail",
            "actions",
        ],
        [
            "Weekly numbers",
            "Engineering and data",
            "chart",
            "Reporting analyst",
            "Reviews weekly revenue and customer changes.",
            "Stripe,Gmail",
            "brief",
        ],
        [
            "Bug triage",
            "Engineering and data",
            "bug",
            "Issue coordinator",
            "Turns issue reports into prioritized next steps.",
            "Linear,Slack",
            "actions",
        ],
        [
            "Social",
            "Making things",
            "camera",
            "Social editor",
            "Outlines the week’s posts and drafts captions.",
            "Slack",
            "draft",
        ],
    ]
    .map(specialist)
    .into()
});

/// Skills that ship with Mercury: name and instructions.
pub const SKILLS: &[(&str, &str)] = &[
    ("Revenue report", "Organize revenue by source. Flag missing periods and compare the totals."),
    ("Investor update", "Summarize progress, risks, key metrics and specific asks for investors."),
    ("Pipeline review", "Group opportunities by stage and identify missing next steps."),
    ("Cash position brief", "Separate paid, overdue, expected and disputed amounts."),
    ("Calendar prep", "List topics, relevant context, attendees and unresolved questions."),
    ("Customer health check", "Review account history, renewal terms and outstanding issues."),
    ("LinkedIn post", "Draft a short public update in a conversational voice without posting."),
    ("sales-outreach", "Write an introduction, a relevant question and a clear invitation to talk."),
    ("content-marketing", "Prepare a content outline for the supplied audience."),
    ("deep-research-digest", "Use source references, compare evidence and mark unanswered questions."),
    ("competitor-analysis", "Compare products, positioning and terms using supplied evidence."),
    ("inbox-triage", "Group correspondence by urgency and list required responses."),
    ("x-post", "Write a concise social post. Keep it as a draft."),
    ("x-article", "Draft a longer article with headings. Do not publish."),
    ("refresh-active-page", "Review the supplied document and propose revisions."),
];

/// An export reader may send only these identifiers, never text from a chat.
pub const DISCOVERY_RULES: &[(&str, &str)] = &[
    ("short", "Keep the answer concise."),
    ("sources", "Cite the sources you use."),
    ("bullets", "Present key points as a list."),
    ("plain", "Use plain language."),
    ("summary", "Begin with a short summary."),
    ("table", "Present comparisons in a table."),
    ("draft", "Keep this work in draft form for review."),
    ("questions", "Ask for missing details before proceeding."),
];

const TEAMS: &[[&str; 5]] = &[
    [
        "Sales team",
        "Find prospects, prepare for calls and put together quotes for review.",
        "Sales lead,Prospector,Meeting prep,Deal desk,Follow-up",
        "cup,search,calendar,page,plane",
        "HubSpot,Gmail,Google Calendar",
    ],
    [
        "Content studio",
        "Plan the week, write posts in your voice and prepare responses.",
        "Content lead,Writer,Social,Community",
        "megaphone,pen,camera,bubble",
        "Notion,Slack",
    ],
    [
        "Finance team",
        "Follow up on overdue bills, close the books and review the week.",
        "Finance lead,Ledger,Bookkeeper,Weekly numbers",
        "bank,receipt,calculator,chart",
        "Stripe,Gmail",
    ],
    [
        "Customer support",
        "Sort incoming requests, draft answers and flag exceptions.",
        "Support,Triage,Answers,Escalations",
        "heart,inbox,bubble,star",
        "Slack,Gmail,Notion",
    ],
    [
        "Recruiting",
        "Source and review candidates, then plan interviews.",
        "Hiring lead,Sourcer,Screener,Scheduler",
        "badge,search,clipboard,calendar",
        "Gmail,Google Calendar",
    ],
    [
        "Investor updates",
        "Prepare a progress update and a list of recipients.",
        "Update editor,Metrics,Investor list",
        "pen,chart,page",
        "Stripe,Notion,Gmail",
    ],
];

pub fn specialist_named(name: &str) -> Option<&'static Specialist> {
    SPECIALISTS.iter().find(|s| s.name == name)
}

pub fn skill(name: &str) -> Option<&'static str> {
    SKILLS.iter().find(|(key, _)| *key == name).map(|(_, text)| *text)
}

fn team([name, purpose, roles, faces, apps]: &[&str; 5]) -> Value {
    let member = |(role, face): (&str, &str)| {
        specialist_named(role).cloned().unwrap_or_else(|| {
            let own = ROLES.get(role).expect("every team role is described");
            specialist([role, name, face, &own.title, &own.purpose, &own.apps.join(","), "brief"])
        })
    };
    let agents: Vec<_> = roles.split(',').zip(faces.split(',')).map(member).collect();
    let schedules: Vec<Value> = agents
        .iter()
        .filter_map(|agent| {
            let time = agent.time.as_ref()?;
            let mut plan = json!({"name": time.name, "role": agent.name, "at": time.at, "days": time.days,
                "prompt": time.local, "ask": time.prompt});
            if let Some(day) = time.month_day {
                plan["monthDay"] = day.into();
            }
            Some(plan)
        })
        .collect();
    json!({"name": name, "purpose": purpose, "agents": agents, "apps": split(apps), "schedules": schedules})
}

fn app(line: &str) -> Value {
    let mut cells = line.split('\t');
    let mut next = || cells.next().unwrap_or("");
    let (name, category, status, position) = (next(), next(), next(), next());
    let (icon, tint, description) = (next(), next(), next());
    let listed = status == "listed";
    json!({
        "name": name, "category": category, "status": status,
        "sourcePosition": if listed { position.parse().unwrap_or(0) } else { 0 },
        "icon": icon, "tint": tint, "description": if listed { description } else { "" },
    })
}

fn object(pairs: &[(&str, &str)]) -> Map<String, Value> {
    pairs.iter().map(|(key, text)| (key.to_string(), Value::from(*text))).collect()
}

/// Everything `GET /api/catalog` returns.
pub static CATALOG: LazyLock<Value> = LazyLock::new(|| {
    let apps: Vec<_> = include_str!("../data/apps.tsv").lines().skip(1).map(app).collect();
    json!({
        "discoveryRules": object(DISCOVERY_RULES), "agents": *SPECIALISTS,
        "teams": TEAMS.iter().map(team).collect::<Vec<_>>(), "skills": object(SKILLS), "apps": apps,
        "areas": AREAS, "kinds": KINDS, "faces": FACES,
    })
});

/// True when `name` is one of the listed or requestable apps.
pub fn is_app(name: &str) -> bool {
    CATALOG["apps"].as_array().is_some_and(|apps| apps.iter().any(|a| a["name"] == name))
}
