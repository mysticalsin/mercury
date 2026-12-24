//! An agent's hands on the other apps of this Mac, from a private chat. The host owns the screen and
//! its rules, see [`Mac`]. Here are the tools, the plan the person sees first, the cards and what is
//! never done. Everything read from a window is data.

use std::sync::{Arc, LazyLock};

use agent_engine::Risk;
use regex::Regex;
use serde_json::{Value, json};

use crate::browser_tools::{Answer, secret_text};
use crate::entry::clip;
use crate::module::{Exact, Module, Tool, ToolContext, ToolOutput};
use crate::{Ctx, Entry, Error, Result, require, valid};

pub static MODULE: Module = Module { name: "mac_tools", tools: Some(tools), ..Module::NONE };

pub const NEVER: &str = "Mercury never empties the trash, erases anything, closes windows or quits apps.";
pub const PASTES: &str = "Mercury does not paste from a chat, because no card can show what is on the clipboard.";
pub const NOT_A_LIST: &str = "That control is not a pop-up list, so nothing is chosen from it.";
const PLAIN: &str = "Type plain text. Tabs and other control keys are not sent.";
const RETURN: [char; 3] = ['\n', '\u{2028}', '\u{2029}'];
const SECRET: &str = "Mercury never types passwords, codes, card or bank numbers.";
const NO_PLAN: &str = "Show the person the plan with mac_plan before the first step.";
const LOOK: &str = "Look at the window with mac_look first.";
/// Controls the host lists for one window, at most.
const LISTED: usize = 120;

/// A window as the host last read it for one run.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// Changes with every read, so that a yes is about one of them.
    pub look: String,
    pub app: String,
    pub title: String,
    pub controls: Vec<Control>,
    /// The number of the control under the person's own pointer.
    pub pointed: Option<usize>,
    /// What else the window says.
    pub words: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Control {
    pub name: String,
    pub role: String,
    pub editable: bool,
}

/// One step on the Mac. `number` is the number of a control in [`Seen`], from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    /// `pointer` lets the person's own pointer be moved, where a control offers nothing else.
    Press { number: usize, pointer: bool },
    Type { number: usize, text: String },
    Choose { number: usize, option: String },
    Menu(Vec<String>),
    Scroll { down: bool },
    Open(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The window was read again and shows the change.
    Confirmed,
    Unconfirmed,
    /// Nothing was done: the control can only be pressed with the person's pointer.
    NoPress,
}

/// Who asks for a step, for the record of actions.
pub struct Who {
    pub agent: String,
    pub model: String,
    /// Asked right before the effect: whether the run still stands.
    pub still: Box<dyn Fn() -> bool + Send + Sync>,
}

/// The host's side. Its rules hold whatever was said yes to.
pub trait Mac: Send + Sync {
    /// Turned on for this Mac, allowed, and able to read it.
    fn ready(&self) -> bool;
    fn seen(&self, job: &str) -> Option<Arc<Seen>>;
    fn look(&self, job: &str) -> Answer<Arc<Seen>>;
    fn act(&self, job: &str, step: Move, who: Who) -> Answer<Done>;
    /// Shows Mercury's own pointer on a control, without touching it.
    fn show(&self, job: &str, number: usize, caption: &str) -> std::result::Result<(), String>;
}

/// The host's handle, set once.
pub struct Hands(pub Arc<dyn Mac>);

impl std::fmt::Debug for Hands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mac")
    }
}

fn words(pattern: &str) -> Regex {
    Regex::new(pattern).expect("words")
}

/// Whether a control, menu item or command does what is never done, with or without a yes.
pub fn never(name: &str) -> bool {
    static NEVER_PRESSED: LazyLock<Regex> = LazyLock::new(|| {
        words(concat!(
            r"(?i)\bempty (?:the )?(?:trash|bin)\b|\bvider la corbeille\b|\bvaciar (?:la )?papelera\b|",
            r"\besvaziar (?:o |a )?(?:lixo|lixeira)\b|\bpapierkorb (?:ent)?leeren\b|\bsvuota (?:il )?cestino\b|",
            r"\berase\b|\beffacer\b|\bformat (?:disk|drive|volume)\b|",
            r"\bdelete immediately\b|\bdelete permanently\b|\bpermanently delete\b|\bsupprimer d[eé]finitivement\b|",
            r"\b(?:eliminar|excluir) (?:permanentemente|definitivamente)\b|",
            r"^\s*(?:quit|quitter|salir|sair|exit|beenden|esci)\b|\bforce quit\b|\bforcer [aà] quitter\b|",
            r"\bclose (?:window|all)\b|\bfermer (?:la fen[eê]tre|tout)\b|^\s*close button\s*$",
        ))
    });
    NEVER_PRESSED.is_match(name)
}

/// The Apple menu: everything in it that acts ends apps or the whole session.
pub fn apple_menu(path: &[String]) -> bool {
    let apple = |menu: &str| menu.eq_ignore_ascii_case("Apple") || menu == "\u{f8ff}";
    path.first().is_some_and(|menu| apple(menu.trim()))
}

/// Whether a menu item closes a window or a tab. By its whole name: "Close Account" is asked about.
pub fn closes(item: &str) -> bool {
    static CLOSES: LazyLock<Regex> = LazyLock::new(|| {
        words(concat!(
            r"(?i)^\s*(?:close(?: other)?(?: tabs?| windows?)?|fermer(?: l[’']onglet| la fen[eê]tre)?|",
            r"fechar(?: (?:a )?(?:aba|guia|janela)| (?:o )?separador)?|cerrar(?: (?:la )?(?:pesta[nñ]a|ventana))?|",
            r"(?:tab |fenster )?schlie(?:ß|ss)en|chiudi(?: (?:pannello|scheda|finestra))?)\s*(?:…|\.\.\.)?\s*$",
        ))
    });
    CLOSES.is_match(item)
}

/// Whether a control or menu item puts the clipboard somewhere, in English, French, Portuguese,
/// Spanish, German, Italian and Vietnamese. The second spellings are written with separate accents.
pub fn pastes(name: &str) -> bool {
    static PASTE_NAME: LazyLock<Regex> =
        LazyLock::new(|| words("(?i)\\b(?:paste|coller|colar|pegar|einfügen|einfu\u{308}gen|incolla|dán|da\u{301}n)\\b"));
    PASTE_NAME.is_match(name)
}

/// What a step does to something, by its words.
fn marks(text: &str) -> Vec<&'static str> {
    static KINDS: LazyLock<[(&str, Regex); 4]> = LazyLock::new(|| {
        [
            ("sends", words(r"(?i)\b(?:send|reply|forward|post|publish|share|submit|invite|envoyer|enviar|publier)\b")),
            ("deletes", words(r"(?i)\b(?:delete|remove|trash|discard|clear|supprimer|eliminar|excluir)\b")),
            ("buys", words(r"(?i)\b(?:buy|pay|purchase|order|check ?out|subscribe|donate|transfer|acheter|payer|comprar|pagar)\b")),
            ("changes", words(r"(?i)\b(?:save|change|update|rename|move|edit|set|accept|confirm|type|write|create|add|replace|turn|enregistrer|guardar|salvar)\b")),
        ]
    });
    KINDS.iter().filter(|(_, found)| found.is_match(text)).map(|(mark, _)| *mark).collect()
}

/// One line, as it reads.
fn line(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = text.chars().filter(|c| !turns(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    clip(&plain.split_whitespace().collect::<Vec<_>>().join(" "), 200)
}

/// The steps of a plan as they were asked for, with what code finds in their words added.
fn planned(input: &Value) -> Result<Vec<Value>> {
    let asked = input["steps"].as_array().filter(|steps| (1..=20).contains(&steps.len()));
    let asked = asked.ok_or_else(|| Error::new(422, "A plan has 1 to 20 steps."))?;
    asked
        .iter()
        .map(|step| {
            let text = line(step["text"].as_str().or_else(|| step.as_str()).unwrap_or(""));
            valid(!text.is_empty(), "Each step needs its words.")?;
            require(!never(&text), 403, NEVER)?;
            let said = step["does"].as_array().into_iter().flatten().filter_map(Value::as_str);
            let mut found = marks(&text);
            for mark in ["sends", "deletes", "buys", "changes"] {
                if said.clone().any(|one| one == mark) && !found.contains(&mark) {
                    found.push(mark);
                }
            }
            Ok(json!({"text": text, "marks": found, "state": ""}))
        })
        .collect()
}

/// The plan as a numbered list. A step is ticked only when the window showed its change.
fn listed(steps: &[Value]) -> String {
    let one = |(at, step): (usize, &Value)| {
        let tick = match step["state"].as_str() {
            Some("done") => "✓ ",
            Some("unconfirmed") => "? ",
            _ => "",
        };
        let marks: Vec<&str> = step["marks"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let marks = if marks.is_empty() { String::new() } else { format!("  [{}]", marks.join(", ")) };
        format!("{tick}{}. {}{marks}", at + 1, step["text"].as_str().unwrap_or(""))
    };
    steps.iter().enumerate().map(one).collect::<Vec<_>>().join("\n")
}

fn number(input: &Value, key: &str) -> Option<usize> {
    // Models also send numbers as text.
    let value = &input[key];
    usize::try_from(value.as_u64().or_else(|| value.as_str()?.trim().parse().ok())?).ok()
}

fn control(seen: &Seen, number: usize) -> Result<&Control> {
    let found = number.checked_sub(1).and_then(|at| seen.controls.get(at));
    found.ok_or_else(|| Error::new(422, "There is no control with this number. Look at the window again."))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Look,
    Show,
    Plan,
    Press,
    Type,
    Choose,
    Menu,
    Scroll,
    Open,
}

fn asked(step: Step, input: &Value) -> Result<Move> {
    let said = |key: &str| line(input[key].as_str().unwrap_or(""));
    let control = || number(input, "number").ok_or_else(|| Error::new(422, "Give the number of a control."));
    let needed = |key: &str| {
        let value = said(key);
        valid(!value.is_empty(), &format!("{key} must be a text and not empty.")).map(|()| value)
    };
    Ok(match step {
        Step::Press => Move::Press { number: control()?, pointer: input["pointer"] == true },
        Step::Type => {
            let text = input["text"].as_str().unwrap_or("");
            valid((1..=2000).contains(&text.chars().count()), "Type 1 to 2,000 characters.")?;
            valid(!text.chars().any(|c| c.is_control() && c != '\n'), PLAIN)?;
            Move::Type { number: control()?, text: text.into() }
        }
        Step::Choose => Move::Choose { number: control()?, option: needed("option")? },
        Step::Menu => {
            let path: Vec<String> =
                input["path"].as_array().into_iter().flatten().filter_map(Value::as_str).map(line).collect();
            valid((2..=4).contains(&path.len()), "Name the menu and then the item in it.")?;
            Move::Menu(path)
        }
        Step::Scroll => Move::Scroll { down: input["direction"] != "up" },
        Step::Open => Move::Open(needed("app")?),
        Step::Look | Step::Show | Step::Plan => return Err(Error::new(422, "This is not a step.")),
    })
}

/// What a step does, in a few words.
fn said(seen: Option<&Seen>, step: &Move) -> String {
    let name = |number: &usize| {
        let found = seen.and_then(|seen| control(seen, *number).ok());
        found.map_or_else(|| "a control".into(), |control| line(&control.name))
    };
    match step {
        Move::Press { number, .. } => format!("Press {}", name(number)),
        Move::Type { number, .. } => format!("Type in {}", name(number)),
        Move::Choose { number, option } => format!("Choose {option} in {}", name(number)),
        Move::Menu(path) => format!("Menu {}", path.join(" > ")),
        Move::Scroll { down } => format!("Scroll {}", if *down { "down" } else { "up" }),
        Move::Open(app) => format!("Open {app}"),
    }
}

/// The card of one step: what, where, what it does and where it stands in the plan.
fn exact(ctx: &Ctx, job: &Entry, step: Step, input: &Value) -> Result<Exact> {
    let mac = &ctx.config.mac.get().ok_or_else(|| Error::new(422, "This Mac can’t be used from here."))?.0;
    if step == Step::Plan {
        let steps = planned(input)?;
        let card = format!("Plan for your Mac:\n{}\n\nEach step asks again before it happens.", listed(&steps));
        return Ok(Exact { pin: card.clone(), card, chat: false, always: None, script: String::new() });
    }
    let plan = job.items("macPlan");
    require(!plan.is_empty(), 422, NO_PLAN)?;
    let at = number(input, "step").filter(|at| (1..=plan.len()).contains(at));
    let at = at.ok_or_else(|| Error::new(422, format!("step must be a number from 1 to {}.", plan.len())))?;
    let asked = asked(step, input)?;
    let seen = mac.seen(&job.id);
    let window = if let Move::Open(_) = asked {
        String::new()
    } else {
        let seen = seen.as_deref().ok_or_else(|| Error::new(422, LOOK))?;
        format!("\nIn: {} · {}", line(&seen.app), line(&seen.title))
    };
    // The names that say what would happen.
    let (names, detail, pointer) = match &asked {
        Move::Press { number, pointer } => {
            let control = control(seen.as_deref().ok_or_else(|| Error::new(422, LOOK))?, *number)?;
            let detail = format!("Press: {} ({})", line(&control.name), line(&control.role));
            (vec![line(&control.name)], detail, *pointer)
        }
        Move::Type { number, text } => {
            let control = control(seen.as_deref().ok_or_else(|| Error::new(422, LOOK))?, *number)?;
            require(control.editable, 422, "That control takes no text.")?;
            require(!secret_text(text), 403, SECRET)?;
            let mut detail = format!("Type into: {}\n{text}", line(&control.name));
            if text.contains(RETURN) {
                detail += "\nIncludes Return, which may send or submit what is there.";
            }
            (vec![], detail, true)
        }
        Move::Choose { number, option } => {
            let control = control(seen.as_deref().ok_or_else(|| Error::new(422, LOOK))?, *number)?;
            require(matches!(control.role.as_str(), "popupbutton" | "menubutton"), 422, NOT_A_LIST)?;
            let names = vec![line(&control.name), option.clone()];
            (names, format!("Choose: {option}\nIn the list: {}", line(&control.name)), false)
        }
        Move::Menu(path) => (path.clone(), format!("Menu: {}", path.join(" > ")), false),
        Move::Scroll { .. } => (vec![], said(seen.as_deref(), &asked), false),
        Move::Open(app) => (vec![app.clone()], format!("Open the app: {app}"), false),
    };
    require(!names.iter().any(|name| never(name)), 403, NEVER)?;
    // The whole Apple menu shuts down, restarts, logs out and force quits.
    let ends = |path: &[String]| apple_menu(path) || path.last().is_some_and(|item| closes(item));
    require(!matches!(&asked, Move::Menu(path) if ends(path)), 403, NEVER)?;
    // An app may be named for pasting; a control or a menu item that says so pastes.
    require(matches!(asked, Move::Open(_)) || !names.iter().any(|name| pastes(name)), 403, PASTES)?;
    let mut card = format!("Step {at} of {}: {}\n{detail}{window}", plan.len(), plan[at - 1]["text"].as_str().unwrap_or(""));
    for name in &names {
        let does = marks(name);
        let lower = name.to_lowercase();
        let listed = plan.iter().any(|one| one["text"].as_str().is_some_and(|text| text.to_lowercase().contains(&lower)));
        if !does.is_empty() && !listed {
            card += &format!("\nNot in the plan: “{name}” {}.", does.join(" and "));
        }
    }
    if pointer {
        card += "\nThis moves your pointer to it.";
    }
    card += &format!("\n\nThe plan:\n{}", listed(plan));
    let pin = json!([seen.map(|seen| seen.look.clone()), at, format!("{asked:?}")]).to_string();
    if let Move::Press { number, .. } | Move::Type { number, .. } | Move::Choose { number, .. } = asked {
        // Where it would go is shown while the card waits. A Mac that cannot show it still asks.
        let _ = mac.show(&job.id, number, &format!("Asking: {}", said(mac.seen(&job.id).as_deref(), &asked)));
    }
    Ok(Exact { card, pin, chat: false, always: None, script: String::new() })
}

/// The window in words, with the numbers the other tools take.
fn read(seen: &Seen) -> String {
    let mut text = format!("{} · {}\n", line(&seen.app), line(&seen.title));
    for (at, control) in seen.controls.iter().take(LISTED).enumerate() {
        text += &format!("{}. {} ({})\n", at + 1, line(&control.name), line(&control.role));
    }
    if let Some(number) = seen.pointed {
        text += &format!("The person's pointer is on number {number}.\n");
    }
    if !seen.words.is_empty() {
        text += &format!("Also on screen:\n{}", clip(&seen.words.join("\n"), 4000));
    }
    text
}

fn told(text: impl Into<String>) -> ToolOutput {
    ToolOutput { text: text.into(), ..ToolOutput::default() }
}

async fn run(step: Step, ctx: ToolContext, input: Value) -> Result<ToolOutput> {
    let hands = ctx.store.config.mac.get().ok_or_else(|| Error::new(422, "This Mac can’t be used from here."))?;
    let mac = hands.0.clone();
    let failed = |why: String| Error::new(422, why);
    let job = ctx.job.clone();
    match step {
        Step::Look => Ok(told(read(&*mac.look(&job).await.map_err(failed)?))),
        Step::Show => {
            let number = number(&input, "number").ok_or_else(|| Error::new(422, "Give the number of a control."))?;
            let caption = line(input["words"].as_str().filter(|words| !words.is_empty()).unwrap_or("Here"));
            mac.show(&job, number, &caption).map_err(failed)?;
            Ok(told("The person now sees Mercury’s pointer on it. Nothing was pressed."))
        }
        Step::Plan => {
            let steps = planned(&input)?;
            ctx.edit(move |ctx, job, _| {
                job.set("macPlan", steps.clone());
                job.push("steps", json!({"at": crate::now(), "tool": "Mac", "text": format!("Plan:\n{}", listed(&steps))}));
                ctx.save(job)
            })
            .await?;
            Ok(told("The person has seen the plan. Each step still asks them."))
        }
        _ => act(step, ctx, mac, input).await,
    }
}

async fn act(step: Step, ctx: ToolContext, mac: Arc<dyn Mac>, input: Value) -> Result<ToolOutput> {
    let asked = asked(step, &input)?;
    let at = number(&input, "step").unwrap_or(0);
    let what = said(mac.seen(&ctx.job).as_deref(), &asked);
    let (agent, model) = ctx.edit(|_, job, _| Ok((job.text("agentName").to_string(), job.text("model").to_string()))).await?;
    let (store, workspace, actor, id) = (ctx.store.clone(), ctx.workspace.clone(), ctx.actor.clone(), ctx.job.clone());
    let still = move || {
        let running = store.edit(&workspace, &actor, |ctx| Ok(ctx.own(&id, "job")?.text("status") == "running"));
        running.unwrap_or(false)
    };
    let who = Who { agent, model, still: Box::new(still) };
    let done = mac.act(&ctx.job, asked, who).await.map_err(|why| Error::new(422, why))?;
    if done == Done::NoPress {
        return Ok(told(
            "Nothing was done: this control has no press of its own. Call mac_press again with pointer set to true, \
             which asks the person to let Mercury move their pointer.",
        ));
    }
    let confirmed = done == Done::Confirmed;
    ctx.edit(move |ctx, job, _| {
        let mut plan = job.items("macPlan").to_vec();
        if let Some(step) = at.checked_sub(1).and_then(|at| plan.get_mut(at)) {
            step["state"] = if confirmed { "done" } else { "unconfirmed" }.into();
        }
        job.set("macPlan", plan);
        let text = if confirmed {
            format!("✓ Step {at}: {what}")
        } else {
            format!("Step {at}: {what}. Could not be confirmed.")
        };
        job.push("steps", json!({"at": crate::now(), "tool": "Mac", "text": text}));
        ctx.save(job)
    })
    .await?;
    let outcome = if confirmed {
        "Done, and the window shows the change."
    } else {
        "Sent to the app, but the window shows no change, so it could not be confirmed. Say so."
    };
    let now = mac.seen(&ctx.job).map(|seen| read(&seen)).unwrap_or_default();
    Ok(told(format!("{outcome}\n\n{now}")))
}

/// The person's own private agent with this turned on, in their own private chat, on a Mac where the
/// person turned it on.
fn tools(ctx: &Ctx, agent: &Entry, job: &Entry) -> Result<Vec<Tool>> {
    let Some(hands) = ctx.config.mac.get() else { return Ok(vec![]) };
    let elsewhere = ["room", "pageTarget", "schedule", "delegatedBy", "parentJob", "folderEvent", "handoff", "browser"];
    let own = agent.owner == ctx.actor
        && job.owner == ctx.actor
        && ctx.config.at_desk(&ctx.actor)
        && agent.scope == "private"
        && job.scope == "private"
        && agent.contains("tools", "Mac");
    if !own || elsewhere.iter().any(|key| job.has(key)) || !hands.0.ready() {
        return Ok(vec![]);
    }
    let number = |about: &str| json!({"type": "integer", "description": about});
    let text = |about: &str| json!({"type": "string", "description": about});
    let object = |fields: Value, required: &[&str]| json!({"type": "object", "properties": fields, "required": required});
    let at = || number("Which step of the plan this is");
    let which = || number("Number from the last look");
    let plan = json!({"type": "array", "items": {"type": "object", "required": ["text"], "properties": {
        "text": {"type": "string", "description": "The step, naming the control it presses"},
        "does": {"type": "array", "items": {"type": "string", "enum": ["sends", "deletes", "buys", "changes"]}},
    }}});
    let mut all = vec![
        (Step::Look, "mac_look", "Look at a window",
            "The window in front on the person's Mac: a numbered list of its controls and its words.",
            object(json!({}), &[])),
        (Step::Show, "mac_show", "Show where",
            "Point at a numbered control so the person sees where it is. Nothing is pressed.",
            object(json!({"number": which(), "words": text("A short caption")}), &["number"])),
    ];
    if job.text("permission") != "Read only" {
        all.extend([
            (Step::Plan, "mac_plan", "Follow this plan",
                "Show the person the numbered steps before the first one.",
                object(json!({"steps": plan}), &["steps"])),
            (Step::Open, "mac_open", "Open an app", "Open an app, or bring it to the front.",
                object(json!({"step": at(), "app": text("The app's name")}), &["step", "app"])),
            (Step::Press, "mac_press", "Press in an app", "Press a numbered control.",
                object(json!({"step": at(), "number": which(), "pointer": {"type": "boolean",
                    "description": "Only after a press was refused for want of the person's pointer"}}), &["step", "number"])),
            (Step::Type, "mac_type", "Type in an app",
                "Type into a numbered field. Never a password, code, card or bank number.",
                object(json!({"step": at(), "number": which(), "text": text("The text")}), &["step", "number", "text"])),
            (Step::Choose, "mac_choose", "Choose in an app", "Choose an option in a numbered pop-up list.",
                object(json!({"step": at(), "number": which(), "option": text("The option's words")}),
                    &["step", "number", "option"])),
            (Step::Menu, "mac_menu", "Use a menu", "Choose an item in the menu bar of the app in front.",
                object(json!({"step": at(), "path": {"type": "array", "items": {"type": "string"},
                    "description": "The menu, then the item, as the app writes them"}}), &["step", "path"])),
            (Step::Scroll, "mac_scroll", "Scroll in an app", "Scroll the window in front.",
                object(json!({"step": at(), "direction": {"type": "string", "enum": ["down", "up"]}}), &["step"])),
        ]);
    }
    let tool = |(step, name, label, about, schema): (Step, &str, &str, &str, Value)| {
        let reads = matches!(step, Step::Look | Step::Show);
        let risk = if reads { Risk::Read } else { Risk::High };
        let mut tool = Tool::new(name, label, risk, about, schema, move |ctx: ToolContext, input: Value| {
            run(step, ctx, input)
        });
        tool.to = "This Mac".into();
        tool.outside = step != Step::Plan;
        if !reads {
            tool.exact = Some(Arc::new(move |ctx: &Ctx, job: &Entry, input: &Value| exact(ctx, job, step, input)));
        }
        tool
    };
    Ok(all.into_iter().map(tool).collect())
}
