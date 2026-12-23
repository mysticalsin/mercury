//! Room creation, participant order and explicit publication of private specialists.

use crew_core::{Entry, workspaces};
use serde_json::{Value, json};

use crate::case::{OTHER, OWNER, denied};
use crate::run::{Run, rev};

#[test]
fn limits_include_the_owner_and_there_is_one_current_lead() {
    let run = Run::new();
    let agents: Vec<String> = (0..13).map(|i| run.hire(&format!("Helper {i}"), json!({})).id).collect();
    run.fails(422, OWNER, "room.save", json!({"name": "Full", "agents": agents}));
    let out = json!({"name": "Out of room", "agents": agents[..4], "lead": agents[9]});
    run.fails(422, OWNER, "room.save", out);
    let full = run.act("room.save", json!({"name": "Team", "agents": agents[..12]}));
    assert_eq!(full["lead"], agents[0].as_str());
    let people: Vec<String> = (0..49).map(|i| format!("p{i}@example.invalid")).collect();
    run.store
        .write(|db| {
            for person in &people {
                workspaces::introduce(db, person)?;
                db.execute(
                    "INSERT INTO members(workspace,address,role) VALUES (?,?,'member')",
                    [&run.wid, person],
                )?;
            }
            Ok(())
        })
        .unwrap();
    let shared = run.shared_hire("Specialist");
    let form = |members: &[String]| json!({"name": "Session", "agents": [shared.id], "members": members});
    run.fails(422, OWNER, "room.save", form(&people));
    run.act("room.save", form(&people[..48]));
    run.fails(422, OWNER, "room.save", form(&[people[1].clone(), people[1].clone()]));
}

#[test]
fn sharing_needs_the_reviewed_version_an_atomic_roster_and_an_admin() {
    let run = Run::new();
    let first = run.hire("First", json!({}));
    let second = run.hire("Second", json!({}));
    let form = |share: &[&Entry]| -> Value {
        let shares: Vec<Value> = share.iter().map(|agent| rev(agent)).collect();
        json!({"name": "Team", "agents": [first.id, second.id], "shared": true, "shareAgents": shares})
    };
    run.fails(422, OWNER, "room.save", form(&[&first]));
    assert_eq!(run.fresh(&first).scope, "private");
    assert!(run.items("room").is_empty());
    let changes = json!({"changes": {"instructions": "Review differently."}});
    let revised = run.does(OWNER, "agent.change", crate::run::edit(&second, changes));
    run.fails(409, OWNER, "room.save", form(&[&first, &second]));
    assert_eq!(run.fresh(&first).scope, "private");
    let good = form(&[&first, &revised]);
    run.join(OTHER, "member");
    run.fails(403, OTHER, "room.save", good.clone());
    let mut short = good.clone();
    short["agents"] = json!([first.id]);
    run.fails(422, OWNER, "room.save", short);
    let shared = run.act("room.save", good);
    assert!(shared.get("shareAgents").is_none());
    assert_eq!(run.try_get(OTHER, &revised.id).unwrap().scope, "workspace");
    assert!(run.items_as(OTHER, "room").is_empty());
    assert!(run.items_as(OTHER, "thread").iter().all(|t| t.text("target") != first.id));
    let lead = json!({"name": "No", "shared": true, "agents": [run.lead.id], "shareAgents": [rev(&run.lead)]});
    run.fails(422, OWNER, "room.save", lead);
    denied(404, run.try_get(OTHER, shared["id"].as_str().unwrap()));
}
