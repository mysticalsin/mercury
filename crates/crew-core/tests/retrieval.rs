//! One search over the Brain and the person's own notes: what it finds, where the words stand,
//! when it says that it found nothing, and who may see what.

use crate::jobs_base;

use std::sync::{Arc, RwLock};

use agent_engine::{Block, ChatRequest, Role, Stop, Turn, Usage};
use crew_core::retrieval::{self, Hit, Origin, Source, Weights};
use crew_core::{Config, Store};
use jobs_base::{Crew, FIXTURE, OTHER, OWNER, Reply};
use serde_json::{Value, json};
use workspace_core::{ActionEdit, CreateMeetingInput, MeetingEdit, NoteEdit, TaskEdit, WorkspaceVault};

const BRAIN: &[(&str, &str)] = &[
    ("Gold plan", "The Gold plan costs 40 euros a month and includes priority support."),
    ("Silver plan", "The Silver plan costs 15 euros a month without phone support."),
    ("Refunds", "Refunds are accepted within 30 days of the purchase."),
    ("Office hours", "The Lisbon office opens at 9 and closes at 18, Monday to Friday."),
    ("Holidays", "Employees get 25 paid holidays each year."),
    ("Acme contract", "The Acme contract renews on 14 March and is owned by Claire Dubois."),
    ("Invoices", "Invoices are sent on the first Friday of the month and are due in 45 days."),
    ("Data hosting", "Customer data is hosted in Frankfurt and never leaves the European Union."),
    ("Expense limit", "Expenses above 500 euros need the approval of a manager."),
    ("Onboarding", "New hires receive a laptop on their first day and a buddy for two weeks."),
    ("Politique de télétravail", "Les salariés peuvent travailler à domicile trois jours par semaine."),
    ("Frais de repas", "Le repas du midi est remboursé jusqu'à 18 euros avec un justificatif."),
    ("Fournisseur café", "Le café est livré chaque lundi par la maison Brûlerie du Port."),
    ("Sécurité", "Les mots de passe sont changés tous les six mois."),
];

const NOTES: &[(&str, &str)] = &[
    ("Garden", "Plant the magnolia in March, near the south wall."),
    ("Boat", "The mooring fee for the harbour is paid in April."),
    ("Car", "The winter tyres are stored at Garage Martin."),
    ("Recipe", "The risotto needs saffron, stock and patience."),
    ("Wifi at home", "The router sits in the hallway cupboard."),
    ("Rendez-vous dentiste", "Le dentiste est le 3 février à 10 heures."),
    ("Cadeaux", "Acheter un vélo rouge pour l'anniversaire de Léa."),
    ("Kite project", "The kite project lead is Amara, and the demo is in June."),
];

const ANSWERED: &[(&str, &str)] = &[
    ("How much is the Gold plan per month?", "Gold plan"),
    ("price of the silver plan", "Silver plan"),
    ("Do we accept refunds after a purchase?", "Refunds"),
    ("When does the Lisbon office open?", "Office hours"),
    ("How many paid holidays do employees get?", "Holidays"),
    ("When does the Acme contract renew?", "Acme contract"),
    ("Who owns the Acme contract?", "Acme contract"),
    ("When are invoices due?", "Invoices"),
    ("Where is customer data hosted?", "Data hosting"),
    ("Which expenses need approval?", "Expense limit"),
    ("Do new hires receive a laptop?", "Onboarding"),
    ("Does the gold plan include priority support?", "Gold plan"),
    ("phone support for the Silver plan", "Silver plan"),
    ("refund period in days", "Refunds"),
    ("office closing time on Friday", "Office hours"),
    ("Is data kept in the European Union?", "Data hosting"),
    ("Claire Dubois contract", "Acme contract"),
    ("invoice sending day", "Invoices"),
    ("manager approval for a big expense", "Expense limit"),
    ("buddy for new hires", "Onboarding"),
    ("Combien de jours de télétravail par semaine ?", "Politique de télétravail"),
    ("teletravail a domicile", "Politique de télétravail"),
    ("Quel est le remboursement du repas du midi ?", "Frais de repas"),
    ("Qui livre le café ?", "Fournisseur café"),
    ("Quand les mots de passe sont-ils changés ?", "Sécurité"),
    ("securite mot de passe", "Sécurité"),
    ("When should I plant the magnolia?", "Garden"),
    ("harbour mooring fee", "Boat"),
    ("Where are the winter tyres stored?", "Car"),
    ("What does the risotto need?", "Recipe"),
    ("Where is the router?", "Wifi at home"),
    ("Quand est le dentiste ?", "Rendez-vous dentiste"),
    ("Quel cadeau pour Léa ?", "Cadeaux"),
    ("Who is the lead of the kite project?", "Kite project"),
    ("kite demo date", "Kite project"),
    ("saffron stock", "Recipe"),
    ("magnolias in March", "Garden"),
    ("Garage Martin tyres", "Car"),
    ("anniversaire vélo", "Cadeaux"),
    ("Acme renewal date", "Acme contract"),
];

const UNANSWERED: &[&str] = &[
    "What is the wifi password of the Tokyo office?",
    "Who is the Zanzibar account manager?",
    "How much does the Platinum plan cost?",
    "What is our parental leave policy?",
    "When does the Globex contract renew?",
    "Which airline do we book for Toronto?",
    "Quel est le code de l'alarme du parking ?",
    "Qui est notre avocat à Montréal ?",
    "Quand arrive la nouvelle imprimante ?",
    "Combien coûte l'abonnement à la piscine ?",
    // Frankfurt is known, and so is a plan with a cost, but no source holds both.
    "How much does the Frankfurt plan cost?",
];

/// A crew whose owner has both stores: records of the Brain and a vault of notes.
fn both() -> (Crew, WorkspaceVault) {
    let mut c = Crew::new();
    let vault = WorkspaceVault::open_or_init(c.dir.path().join("vault"), "Notes").unwrap();
    for (title, body) in NOTES {
        vault.save_note(NoteEdit { title: Some((*title).into()), body: Some((*body).into()), ..NoteEdit::default() }).unwrap();
    }
    let notebook = Arc::new(RwLock::new(vault.clone()));
    let config = Config { user: OWNER.into(), notebook: Some(notebook), ..Config::default() };
    *config.models.write().unwrap() = vec!["Local tools".into(), FIXTURE.into()];
    c.store = Store::open(c.store.path(), Arc::new(config)).unwrap();
    c.restart();
    c.change(&c.lead, json!({"model": FIXTURE}));
    for (title, text) in BRAIN {
        c.act_as(OWNER, "brain.add", json!({"title": title, "text": text})).unwrap();
    }
    (c, vault)
}

fn find(c: &Crew, person: &str, query: &str) -> Vec<Hit> {
    retrieval::find(&c.store, person, Some(&c.wid), query, 5).unwrap().hits
}

fn titles(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.title.as_str()).collect()
}

#[test]
fn questions_find_their_source_and_questions_without_one_find_nothing() {
    let (c, _) = both();
    assert_eq!((ANSWERED.len(), UNANSWERED.len()), (40, 11));
    let mut wrong = Vec::new();
    for (question, expected) in ANSWERED {
        let hits = find(&c, OWNER, question);
        if hits.first().map(|hit| hit.title.as_str()) != Some(expected) {
            wrong.push(format!("{question} -> {:?}, not {expected}", titles(&hits)));
        }
    }
    for question in UNANSWERED {
        let hits = find(&c, OWNER, question);
        if !hits.is_empty() {
            wrong.push(format!("{question} -> {:?}, not nothing", titles(&hits)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_misspelled_name_in_a_title_is_still_found() {
    let (c, _) = both();
    assert_eq!(titles(&find(&c, OWNER, "Gardne"))[0], "Garden");
    assert_eq!(titles(&find(&c, OWNER, "Onbording"))[0], "Onboarding");
}

#[test]
fn somebody_elses_private_item_is_never_found_or_counted() {
    let (c, _) = both();
    c.join();
    c.act_as(OTHER, "brain.add", json!({"title": "Salary", "text": "My salary review is about the heliotrope bonus."})).unwrap();
    assert_eq!(titles(&find(&c, OTHER, "heliotrope bonus")), ["Salary"]);
    assert!(find(&c, OWNER, "heliotrope bonus").is_empty());
    let near = find(&c, OWNER, "salary review");
    assert!(near.iter().all(|hit| hit.title != "Salary" && !hit.passage.contains("heliotrope")), "{near:?}");
    let all = retrieval::find(&c.store, OWNER, None, "heliotrope", 50).unwrap().hits;
    assert!(all.is_empty(), "{all:?}");
    // And the other person has none of the owner's notes.
    assert!(find(&c, OTHER, "magnolia").is_empty());
}

#[test]
fn locked_notes_are_in_no_answer() {
    let (c, vault) = both();
    let garden = vault.load_notes().into_iter().find(|n| n.title == "Garden").unwrap();
    assert!(!find(&c, OWNER, "magnolia").is_empty());
    vault.lock_note(&garden.id, "a long passphrase").unwrap();
    for query in ["magnolia", "Garden", "plant in March"] {
        let hits = find(&c, OWNER, query);
        assert!(hits.iter().all(|hit| !hit.passage.contains("magnolia") && hit.title != "Garden"), "{query}: {hits:?}");
    }
}

#[test]
fn the_passage_is_marked_where_it_stands_also_after_an_edit() {
    let (c, vault) = both();
    let marked = |text: &str, hit: &Hit| -> String { text.chars().skip(hit.start).take(hit.end - hit.start).collect() };
    let body = |title: &str| vault.load_notes().into_iter().find(|n| n.title == title).unwrap();
    let before = find(&c, OWNER, "mooring fee").remove(0);
    assert_eq!(marked(&body("Boat").body, &before), before.passage);
    assert!(before.passage.contains("mooring fee"));

    let boat = body("Boat");
    let edited = format!("Été: ça change.\n\nNew paragraph first.\n\n{}", boat.body);
    let edit = NoteEdit { id: Some(boat.id), body: Some(edited), version: Some(boat.version), ..NoteEdit::default() };
    vault.save_note(edit).unwrap();
    let after = find(&c, OWNER, "mooring fee").remove(0);
    assert!(after.start > before.start, "{after:?}");
    assert_eq!(marked(&body("Boat").body, &after), after.passage);
}

#[test]
fn the_weights_change_the_order() {
    let source = |id: &str, text: &str, date: i64, origin| Source {
        store: "knowledge".into(),
        id: id.into(),
        version: 1.into(),
        title: id.into(),
        labels: String::new(),
        text: text.into(),
        path: String::new(),
        date,
        readers: "workspace".into(),
        origin,
        vectors: None,
    };
    let now = chrono::Utc::now().timestamp_millis();
    let sources = [
        source("new", "Price of the widget is nine.", now, Origin::Copy),
        source("site", "Price of the widget is eight.", now - 900 * 86_400_000, Origin::Website),
    ];
    let first = |weights| retrieval::rank(&sources, None, "widget price", weights, false, 5)[0].id.clone();
    assert_eq!(first(Weights::default()), "site");
    assert_eq!(first(Weights { origin: 0.0, ..Weights::default() }), "new");
}

#[test]
fn a_person_sets_how_much_each_thing_counts() {
    let (c, _) = both();
    let save = |value: i64| {
        c.act_as(OWNER, "settings", json!({"group": "personal", "values": {"searchAge": value}}))
    };
    assert!(save(200).is_ok());
    assert!(save(37).is_err(), "only the steps the screen offers");
}

#[test]
fn sentences_without_a_source_are_marked() {
    let said = "The plan costs 40 euros [1]. It is the best one for everybody. See below:\n- Support is included. [2]\n- Nobody knows the exact date.";
    let marked = retrieval::mark_unsourced(said, 2);
    assert_eq!(
        marked,
        "The plan costs 40 euros [1]. It is the best one for everybody. (not from your sources) See below:\n- Support is included. [2]\n- Nobody knows the exact date. (not from your sources)"
    );
    assert!(retrieval::mark_unsourced("This number is not there [7].", 2).ends_with(retrieval::UNSOURCED));
    for cited in ["The plan costs 40 euros a month [1, 2].", "The plan costs 40 euros a month [1-3].", "[2, 3] both say so."] {
        assert_eq!(retrieval::mark_unsourced(cited, 3), cited);
    }
    assert!(retrieval::mark_unsourced("The plan costs 40 euros [1, 9].", 2).ends_with(retrieval::UNSOURCED));
}

fn uses(calls: &[(&str, Value)]) -> Reply {
    let call = |(i, (name, input)): (usize, &(&str, Value))| Block::ToolUse {
        id: format!("call-{name}-{i}"),
        name: (*name).into(),
        input: input.clone(),
    };
    Reply::Turn(Turn {
        blocks: calls.iter().enumerate().map(call).collect(),
        stop: Stop::ToolUse,
        usage: Usage { input: 10, output: 5, cached: 0 },
    })
}

fn results(c: &Crew) -> Vec<String> {
    let requests: Vec<ChatRequest> = c.script.requests.lock().unwrap().clone();
    let last = requests.last().unwrap().messages.last().unwrap();
    assert_eq!(last.role, Role::User);
    let result = |block: &Block| match block {
        Block::ToolResult { content, .. } => Some(content.clone()),
        _ => None,
    };
    last.blocks.iter().filter_map(result).collect()
}

/// `mooring` is in a note only and `refunds` in the Brain only.
#[test]
fn both_tools_of_an_agent_and_search_find_a_fact_in_each_store() {
    let (c, _) = both();
    let calls = ["search_brain", "search_notes"]
        .into_iter()
        .flat_map(|tool| [(tool, json!({"query": "mooring fee"})), (tool, json!({"query": "refunds"}))])
        .collect::<Vec<_>>();
    c.script.replies.lock().unwrap().extend([uses(&calls), Reply::Text("Done.")]);
    c.settle(&c.send("Look it up"));
    let found = results(&c);
    assert_eq!(found.len(), 4);
    for (at, text) in found.iter().enumerate() {
        let fact = ["paid in April", "within 30 days"][at % 2];
        assert!(text.contains(fact), "{at}: {text}");
    }

    // The first reading may index the whole folder, so it is not done while the run is being saved.
    let asked = c.send("/search mooring fee");
    assert_eq!(c.advance(&asked).text("status"), "running");
    let note = c.settle(&asked);
    assert!(note.text("result").contains("paid in April"), "{}", note.text("result"));
    let record = c.settle(&c.send("/search refunds"));
    assert!(record.text("result").contains("within 30 days"), "{}", record.text("result"));
    let nothing = c.settle(&c.send("/search Zanzibar"));
    assert_eq!(nothing.text("result"), retrieval::NOT_FOUND);
}

#[test]
fn what_an_agent_reads_from_the_brain_through_search_notes_stays_with_who_may_read_it() {
    let (c, _) = both();
    let (scout, _) = c.hire("Scout", json!({"model": FIXTURE}));
    let fact = json!({"title": "Vault code", "text": "The heliotrope code is seven.", "agent": c.lead.id});
    c.act_as(OWNER, "brain.add", fact).unwrap();
    let call = uses(&[("search_notes", json!({"query": "heliotrope"}))]);
    c.script.replies.lock().unwrap().extend([call, Reply::Text("It is seven [1].")]);
    let done = c.settle(&c.send("Look it up"));
    assert!(results(&c)[0].contains("[1] Vault code"), "{:?}", results(&c));
    assert_eq!(done.items("citations")[0]["title"], "Vault code", "{:?}", done.items("citations"));
    let handed = c.try_send("Read this", json!({"delegate": scout.id, "handoff": done.id}));
    assert_eq!(jobs_base::status(handed), 422);
}

#[test]
fn tags_owners_attendees_and_what_a_meeting_lists_can_be_searched() {
    let (c, vault) = both();
    let tagged = NoteEdit { title: Some("Trip".into()), body: Some("Two nights by the sea.".into()), tags: Some(vec!["budget".into()]), ..NoteEdit::default() };
    vault.save_note(tagged).unwrap();
    let task = TaskEdit { title: Some("Book the room".into()), assignee: Some("Ferdinand".into()), ..TaskEdit::default() };
    vault.save_task(task).unwrap();
    let meeting = CreateMeetingInput {
        title: "Planning".into(),
        transcript: "We talked for an hour.".into(),
        attendees: vec!["Zoltan".into()],
        department: None,
        duration_minutes: None,
        date: None,
        recording: None,
    };
    let meeting = vault.create_meeting(meeting).unwrap();
    let edit = MeetingEdit {
        action_items: Some(vec![ActionEdit { text: "Order the lanterns".into(), done: false }]),
        risks: Some(vec!["The ferry may be cancelled".into()]),
        ..MeetingEdit::default()
    };
    vault.update_meeting(&meeting.id, edit).unwrap();
    for (query, title) in [("budget", "Trip"), ("Ferdinand", "Book the room"), ("Zoltan", "Planning"), ("lanterns", "Planning"), ("ferry", "Planning")] {
        assert_eq!(titles(&find(&c, OWNER, query)).first(), Some(&title), "{query}");
    }
}

#[test]
fn a_title_made_of_common_words_is_still_found() {
    let (c, vault) = both();
    for title in ["Brief", "Research", "To do", "List"] {
        let note = NoteEdit { title: Some(title.into()), body: Some("Nothing special.".into()), ..NoteEdit::default() };
        vault.save_note(note).unwrap();
    }
    for title in ["Brief", "Research", "To do", "List"] {
        assert_eq!(titles(&find(&c, OWNER, title)), [title], "{title}");
    }
    assert!(find(&c, OWNER, "what is it about?").is_empty());
}

#[test]
fn a_greeting_or_a_new_sentence_is_no_name_a_source_has_to_know() {
    let (c, _) = both();
    for question in [
        "Hi Mercury, when does the Acme contract renew?",
        "I need a hand. Summarise the Acme contract",
        "When does Acme renew? Thanks",
        "Hello Tony. Does the Acme contract renew in April?",
        "Hi Zoltan, when does the Acme contract renew?",
        "When does the Acme contract renew? Asking for Friday",
    ] {
        assert_eq!(titles(&find(&c, OWNER, question)).first(), Some(&"Acme contract"), "{question}");
    }
}

#[test]
fn a_question_of_very_many_words_is_looked_for_by_its_first_two_hundred() {
    let text: String = (0..200).map(|n| format!("harbour{n} ")).collect();
    let source = Source { store: "note".into(), id: "n".into(), version: json!(1), title: "Harbour".into(), labels: String::new(),
        text: text.clone(), path: String::new(), date: 0, readers: "yours".into(), origin: Origin::Yours, vectors: None };
    let more: String = (0..2_000).map(|n| format!("other{n} ")).collect();
    let hits = retrieval::rank(&[source], None, &format!("{text}{more}"), Weights::default(), false, 5);
    assert_eq!(titles(&hits), ["Harbour"], "what follows the first two hundred words is not looked for");
}

#[test]
fn words_inside_attached_files_are_found_until_the_note_is_locked() {
    let (c, vault) = both();
    let save = |title: &str| vault.save_note(NoteEdit { title: Some(title.into()), body: Some("See the file.".into()), ..NoteEdit::default() }).unwrap();
    let note = save("Invoice file");
    vault.add_note_attachment(&note.id, "invoice.txt", "text/plain", b"Acme invoice 4471: 12,500 EUR due 15 January 2027.").unwrap();
    for question in ["What is the amount of the Acme invoice 4471?", "12,500"] {
        let hits = find(&c, OWNER, question);
        assert_eq!(hits.first().map(|hit| hit.title.as_str()), Some("Invoice file"), "{question}: {:?}", titles(&hits));
        assert!(hits[0].passage.contains("12,500"), "{}", hits[0].passage);
    }
    vault.lock_note(&note.id, "a long passphrase").unwrap();
    assert!(find(&c, OWNER, "4471").is_empty());
}

#[test]
fn a_word_and_its_endings_find_each_other() {
    let (c, vault) = both();
    for (title, body) in [("Priya", "Priya promised the warehouse export."), ("Monday", "The briefing is on Monday.")] {
        vault.save_note(NoteEdit { title: Some(title.into()), body: Some(body.into()), ..NoteEdit::default() }).unwrap();
    }
    assert_eq!(titles(&find(&c, OWNER, "What did Priya promise?"))[0], "Priya");
    assert_eq!(titles(&find(&c, OWNER, "briefings"))[0], "Monday");
}
