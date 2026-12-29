//! Accounts of a server: links, passwords, sessions and waits. All identities are synthetic.
//! Passwords are hashed few times here, except where the real count is what is tested.

use std::fs;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crew_core::account_removal::{self, Confirmation};
use crew_core::sign_in::{
    Accounts, DEVICE_CODE_FOR, Joining, LINK_FOR, OWNER_LINK_FOR, ROUNDS, SESSION_FOR, Signed, UNUSED_FOR, link_address,
};
use crew_core::{Config, Result, Store};

const OWNER: &str = "owner@example.invalid";
const PAT: &str = "pat@example.invalid";
const PASSWORD: &str = "correct horse battery";
const WRONG: &str = "That email and password don’t match.";
/// Any fixed moment. The tests move it themselves.
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

struct Server {
    dir: tempfile::TempDir,
    store: Arc<Store>,
    accounts: Accounts,
}

fn accounts(store: &Arc<Store>, rounds: u32) -> Accounts {
    Accounts::with_rounds(store.clone(), NonZeroU32::new(rounds).unwrap())
}

impl Server {
    fn new() -> Self {
        Self::rounds(10)
    }

    fn rounds(rounds: u32) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("workspace.sqlite"), Arc::new(Config::default())).unwrap();
        Self { accounts: accounts(&store, rounds), dir, store }
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("workspace.sqlite")
    }

    fn join(&self, address: &str, at: i64) -> Signed {
        let code = self.accounts.link_code(address, at).unwrap();
        self.use_code(&code, PASSWORD, at).unwrap()
    }

    fn owner(&self) -> Signed {
        let code = self.accounts.owner_code(NOW).unwrap();
        let joining = Joining { address: OWNER, name: "Robin", password: PASSWORD };
        self.accounts.use_code(&code, joining, "Laptop", NOW).unwrap()
    }

    fn use_code(&self, code: &str, password: &str, at: i64) -> Result<Signed> {
        self.accounts.use_code(code, Joining { password, ..Joining::default() }, "Phone", at)
    }

    fn sign_in(&self, address: &str, password: &str, at: i64) -> Result<Signed> {
        self.accounts.sign_in(address, password, None, "Laptop", at)
    }

    fn number(&self, sql: &str) -> i64 {
        self.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

#[track_caller]
fn refused<T>(status: u16, result: Result<T>) -> String {
    let error = result.err().expect("a refusal");
    assert_eq!(error.status, status, "{}", error.message);
    error.message
}

#[test]
fn a_new_password_is_hashed_600_000_times_and_the_count_is_kept_with_it() {
    let server = Server::new();
    let shipped = Accounts::new(server.store.clone());
    let code = shipped.link_code(PAT, NOW).unwrap();
    shipped.use_code(&code, Joining { password: PASSWORD, ..Joining::default() }, "Phone", NOW).unwrap();
    assert_eq!(ROUNDS, 600_000);
    let (method, rounds, salt, hash): (String, u32, Vec<u8>, Vec<u8>) = server
        .store
        .read(|db| {
            let sql = "SELECT method,rounds,salt,hash FROM credentials";
            Ok(db.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?)
        })
        .unwrap();
    assert_eq!((method.as_str(), rounds, salt.len()), ("pbkdf2-sha256", 600_000, 32));
    let rounds = NonZeroU32::new(rounds).unwrap();
    let kept = ring::pbkdf2::verify(ring::pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, PASSWORD.as_bytes(), &hash);
    assert!(kept.is_ok());
    // A server with another count still reads the one stored with this password.
    assert!(server.sign_in(PAT, PASSWORD, NOW).is_ok());
}

#[test]
fn every_password_has_its_own_salt() {
    let server = Server::new();
    server.join(OWNER, NOW);
    server.join(PAT, NOW);
    assert_eq!(server.number("SELECT COUNT(DISTINCT salt) FROM credentials"), 2);
    assert_eq!(server.number("SELECT COUNT(DISTINCT hash) FROM credentials"), 2);
}

#[test]
fn a_right_a_wrong_and_an_unknown_password_take_about_the_same_time() {
    let server = Server::rounds(200_000);
    server.join(PAT, NOW);
    server.join("off@example.invalid", NOW);
    server.accounts.disable("off@example.invalid", NOW).unwrap();
    // One try of each in turn and the quickest of each, until they are alike. A busy computer only
    // ever makes a try slower, so it does not decide the answer.
    // A right password that is still refused does no more and no less than a wrong one, so the two
    // can be compared without the writing that a sign-in adds.
    let mut quickest = [f64::MAX; 3];
    let alike = |[wrong, right, unknown]: [f64; 3]| [right, unknown].iter().all(|taken| (0.5..2.0).contains(&(taken / wrong)));
    let mut turn = 0;
    while turn < 9 || (turn < 60 && !alike(quickest)) {
        let tries = [(PAT, "not the password"), ("off@example.invalid", PASSWORD), (OWNER, PASSWORD)];
        for (best, (address, password)) in quickest.iter_mut().zip(tries) {
            let started = Instant::now();
            // Days apart, so that no wait is in the way.
            let _ = server.sign_in(address, password, NOW + turn * 2 * DAY);
            *best = best.min(started.elapsed().as_secs_f64());
        }
        turn += 1;
    }
    assert!(alike(quickest), "wrong, right, unknown: {quickest:?}");
    // And the one that gets in is never the quicker answer.
    let started = Instant::now();
    assert!(server.sign_in(PAT, PASSWORD, NOW + 200 * DAY).is_ok());
    assert!(started.elapsed().as_secs_f64() >= quickest[0] * 0.5);
}

#[test]
fn an_unknown_person_and_a_wrong_password_get_the_same_answer() {
    let server = Server::new();
    server.join(PAT, NOW);
    server.accounts.link_code("new@example.invalid", NOW).unwrap();
    for (address, password) in [(PAT, "not the password"), (OWNER, PASSWORD), ("new@example.invalid", ""), ("nonsense", PASSWORD)] {
        assert_eq!(refused(401, server.sign_in(address, password, NOW)), WRONG, "{address}");
    }
    let signed = server.sign_in("  PAT@Example.invalid ", PASSWORD, NOW).unwrap();
    assert_eq!(signed.person.address, PAT);
}

#[test]
fn the_first_owner_link_works_once_and_for_an_hour() {
    let server = Server::new();
    let late = server.accounts.owner_code(NOW).unwrap();
    let joining = || Joining { address: OWNER, name: "Robin", password: PASSWORD };
    refused(404, server.accounts.use_code(&late, joining(), "Laptop", NOW + OWNER_LINK_FOR));
    let replaced = server.accounts.owner_code(NOW).unwrap();
    let code = server.accounts.owner_code(NOW).unwrap();
    refused(404, server.accounts.use_code(&replaced, joining(), "Laptop", NOW));
    // Something wrong in what was typed leaves the link usable.
    let short = Joining { password: "eleven char", ..joining() };
    assert!(refused(422, server.accounts.use_code(&code, short, "Laptop", NOW)).contains("12"));
    let nobody = Joining { address: "", ..joining() };
    refused(422, server.accounts.use_code(&code, nobody, "Laptop", NOW));
    let signed = server.accounts.use_code(&code, joining(), "Laptop", NOW + OWNER_LINK_FOR - 1).unwrap();
    assert!(signed.person.owner);
    assert_eq!((signed.person.address.as_str(), signed.person.name.as_str()), (OWNER, "Robin"));
    refused(404, server.accounts.use_code(&code, joining(), "Laptop", NOW));
    refused(409, server.accounts.owner_code(NOW));
    assert!(server.accounts.has_owner().unwrap());
}

#[test]
fn a_join_link_works_once_and_for_seven_days() {
    let server = Server::new();
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    refused(404, server.use_code(&code, PASSWORD, NOW + LINK_FOR));
    let mut changed = code.clone();
    changed.pop();
    changed.push(if code.ends_with('A') { 'B' } else { 'A' });
    for wrong in [changed.as_str(), "", "nothing", &code[..code.find('.').unwrap() + 1]] {
        refused(404, server.use_code(wrong, PASSWORD, NOW));
    }
    let signed = server.use_code(&code, PASSWORD, NOW + LINK_FOR - 1).unwrap();
    assert!(!signed.person.owner);
    // The person was chosen by whoever made the link, not by who opened it.
    assert_eq!(signed.person.address, PAT);
    refused(404, server.use_code(&code, "another long password", NOW));
}

#[test]
fn a_new_link_replaces_the_lost_password_and_signs_out_every_device() {
    let server = Server::new();
    let before = server.join(PAT, NOW).token;
    let first = server.accounts.link_code(PAT, NOW).unwrap();
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    refused(404, server.use_code(&first, "a brand new password", NOW));
    let after = server.use_code(&code, "a brand new password", NOW).unwrap();
    refused(401, server.accounts.session(&before, NOW));
    assert!(server.accounts.session(&after.token, NOW).is_ok());
    refused(401, server.sign_in(PAT, PASSWORD, NOW));
    assert!(server.sign_in(PAT, "a brand new password", NOW + DAY * 2).is_ok());
}

#[test]
fn a_session_ends_when_unused_and_when_old() {
    let server = Server::new();
    let token = server.join(PAT, NOW).token;
    let session = server.accounts.session(&token, NOW + UNUSED_FOR - 1).unwrap();
    assert_eq!((session.person.address.as_str(), session.since), (PAT, NOW));
    refused(401, server.accounts.session(&token, NOW + 2 * UNUSED_FOR));
    // Used often, it still ends after ninety days.
    let token = server.sign_in(PAT, PASSWORD, NOW).unwrap().token;
    let mut at = NOW;
    while at + 10 * DAY < NOW + SESSION_FOR {
        at += 10 * DAY;
        server.accounts.session(&token, at).unwrap();
    }
    refused(401, server.accounts.session(&token, NOW + SESSION_FOR));
    for wrong in ["", "x.y", &format!("{}.guess", token.split('.').next().unwrap())] {
        refused(401, server.accounts.session(wrong, NOW));
    }
}

#[test]
fn a_person_sees_their_devices_and_can_end_them() {
    let server = Server::new();
    let phone = server.join(PAT, NOW);
    let laptop = server.sign_in(PAT, PASSWORD, NOW + 1).unwrap();
    let owner = server.join(OWNER, NOW);
    let devices = server.accounts.sessions(&phone.person.account, NOW + 2).unwrap();
    assert_eq!(devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Laptop", "Phone"]);
    // Nobody ends a session of somebody else.
    refused(404, server.accounts.end_session(&owner.person, &devices[0].id, NOW));
    server.accounts.end_session(&phone.person, &devices[0].id, NOW).unwrap();
    refused(401, server.accounts.session(&laptop.token, NOW));
    assert!(server.accounts.session(&phone.token, NOW).is_ok());

    server.sign_in(PAT, PASSWORD, NOW).unwrap();
    assert_eq!(server.accounts.end_sessions(Some(PAT), NOW).unwrap(), 2);
    refused(401, server.accounts.session(&phone.token, NOW));
    assert!(server.accounts.session(&owner.token, NOW).is_ok());
    refused(404, server.accounts.end_sessions(Some("nobody@example.invalid"), NOW));
    assert_eq!(server.accounts.end_sessions(None, NOW).unwrap(), 1);
    refused(401, server.accounts.session(&owner.token, NOW));
}

#[test]
fn a_code_from_a_signed_in_device_connects_a_mac_once_and_for_ten_minutes() {
    let server = Server::new();
    let phone = server.join(PAT, NOW).token;
    refused(401, server.accounts.device_code("x.y", NOW));
    let late = server.accounts.device_code(&phone, NOW).unwrap();
    refused(404, server.accounts.use_device_code(&late, "Mac", NOW + DEVICE_CODE_FOR));
    let replaced = server.accounts.device_code(&phone, NOW).unwrap();
    let code = server.accounts.device_code(&phone, NOW).unwrap();
    assert_eq!(code.len(), 9, "{code}");
    refused(404, server.accounts.use_device_code(&replaced, "Mac", NOW));
    // Typed the way people type: small letters, spaces instead of the line.
    let typed = format!(" {} ", code.to_lowercase().replace('-', " "));
    let mac = server.accounts.use_device_code(&typed, "Mac", NOW + DEVICE_CODE_FOR - 1).unwrap();
    assert_eq!(mac.person.address, PAT);
    assert!(server.accounts.session(&mac.token, NOW + DEVICE_CODE_FOR).is_ok());
    refused(404, server.accounts.use_device_code(&code, "Mac", NOW));
    for nonsense in ["", "ABCD", "ééééé", "ABCD-EFGH-JKLM"] {
        refused(404, server.accounts.use_device_code(nonsense, "Mac", NOW));
    }
}

#[test]
fn a_code_for_a_mac_is_gone_after_five_wrong_tries() {
    let server = Server::new();
    let phone = server.join(PAT, NOW).token;
    let wrong = |code: &str| {
        let last = if code.ends_with('2') { "3" } else { "2" };
        format!("{}{last}", &code[..code.len() - 1])
    };
    let code = server.accounts.device_code(&phone, NOW).unwrap();
    for _ in 0..4 {
        refused(404, server.accounts.use_device_code(&wrong(&code), "Mac", NOW));
    }
    assert!(server.accounts.use_device_code(&code, "Mac", NOW).is_ok());
    let code = server.accounts.device_code(&phone, NOW).unwrap();
    for _ in 0..5 {
        refused(404, server.accounts.use_device_code(&wrong(&code), "Mac", NOW));
    }
    refused(404, server.accounts.use_device_code(&code, "Mac", NOW));
}

#[test]
fn a_code_for_a_mac_ends_with_the_session_that_made_it() {
    let server = Server::new();
    let phone = server.join(PAT, NOW);
    let code = server.accounts.device_code(&phone.token, NOW).unwrap();
    let session = server.accounts.session(&phone.token, NOW).unwrap();
    server.accounts.end_session(&phone.person, &session.id, NOW).unwrap();
    refused(404, server.accounts.use_device_code(&code, "Mac", NOW));
}

#[test]
fn signing_out_everywhere_ends_links_and_asks_for_a_new_password() {
    let server = Server::new();
    let token = server.join(PAT, NOW).token;
    server.join(OWNER, NOW);
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    assert_eq!(server.accounts.end_sessions(Some(PAT), NOW).unwrap(), 1);
    refused(401, server.accounts.session(&token, NOW));
    refused(404, server.use_code(&code, PASSWORD, NOW));
    assert_eq!(refused(401, server.sign_in(PAT, PASSWORD, NOW)), WRONG);
    // Ending everybody's sessions takes nobody's password away.
    server.accounts.end_sessions(None, NOW).unwrap();
    assert!(server.sign_in(OWNER, PASSWORD, NOW).is_ok());
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    assert!(server.use_code(&code, "a brand new password", NOW).is_ok());
}

#[test]
fn a_person_who_is_switched_off_gets_in_nowhere() {
    let server = Server::new();
    let owner = server.owner();
    let pat = server.join(PAT, NOW);
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    server.accounts.disable(PAT, NOW).unwrap();
    refused(401, server.accounts.session(&pat.token, NOW));
    assert_eq!(refused(401, server.sign_in(PAT, PASSWORD, NOW)), WRONG);
    refused(404, server.use_code(&code, PASSWORD, NOW));
    refused(403, server.accounts.link_code(PAT, NOW));
    refused(422, server.accounts.disable(OWNER, NOW));
    assert!(server.accounts.session(&owner.token, NOW).is_ok());
    let people = server.accounts.people(NOW).unwrap();
    let seen: Vec<_> = people.iter().map(|p| (p.address.as_str(), p.owner, p.joined, p.disabled, p.sessions)).collect();
    assert_eq!(seen, [(OWNER, true, true, false, 1), (PAT, false, true, true, 0)]);
}

#[test]
fn a_person_who_was_switched_off_can_be_switched_on_again() {
    let server = Server::new();
    let old = server.join(PAT, NOW);
    server.accounts.disable(PAT, NOW).unwrap();
    server.accounts.enable("  PAT@Example.invalid ", NOW).unwrap();
    // What was ended stays ended; the password is the one they had.
    refused(401, server.accounts.session(&old.token, NOW));
    assert!(server.sign_in(PAT, PASSWORD, NOW).is_ok());
    assert!(server.accounts.link_code(PAT, NOW).is_ok());
    refused(409, server.accounts.enable(PAT, NOW));
    refused(404, server.accounts.enable("nobody@example.invalid", NOW));
    assert_eq!(server.number("SELECT COUNT(*) FROM action_record WHERE kind='account' AND outcome='Switched on'"), 1);
}

#[test]
fn waits_grow_for_one_account_and_end_with_time() {
    let server = Server::new();
    server.join(PAT, NOW);
    let wrong = |at| refused(401, server.sign_in(PAT, "not the password", at));
    for _ in 0..3 {
        wrong(NOW);
    }
    // Now even the right password waits.
    assert!(refused(429, server.sign_in(PAT, PASSWORD, NOW)).contains("1 s"));
    wrong(NOW + 1000);
    assert!(refused(429, server.sign_in(PAT, PASSWORD, NOW + 1000)).contains("2 s"));
    wrong(NOW + 3000);
    assert!(refused(429, server.sign_in(PAT, PASSWORD, NOW + 3000)).contains("4 s"));
    // A try during a wait does not make it longer.
    assert!(server.sign_in(PAT, PASSWORD, NOW + 7000).is_ok());
    // Signing in starts the count again.
    wrong(NOW + 8000);
    assert!(server.sign_in(PAT, PASSWORD, NOW + 8000).is_ok());
    // However long somebody guesses, the wait stays at five minutes.
    let mut at = NOW + DAY;
    for _ in 0..30 {
        wrong(at);
        at += 300_000;
    }
    assert!(server.sign_in(PAT, PASSWORD, at).is_ok());
    // An address that does not exist waits the same way.
    for _ in 0..3 {
        refused(401, server.sign_in(OWNER, PASSWORD, at));
    }
    refused(429, server.sign_in(OWNER, PASSWORD, at));
}

#[test]
fn waits_also_grow_for_one_address_that_tries_many_accounts() {
    let server = Server::new();
    server.join(PAT, NOW);
    let from = |source: &str, address: &str, password: &str| {
        server.accounts.sign_in(address, password, Some(source), "Laptop", NOW)
    };
    for turn in 0..9 {
        refused(401, from("192.0.2.1", &format!("guess{turn}@example.invalid"), PASSWORD));
    }
    // Signing in to an account of one's own does not clear the count.
    assert!(from("192.0.2.1", PAT, PASSWORD).is_ok());
    refused(401, from("192.0.2.1", "guess9@example.invalid", PASSWORD));
    refused(429, from("192.0.2.1", PAT, PASSWORD));
    assert!(from("192.0.2.2", PAT, PASSWORD).is_ok());
}

#[test]
fn people_who_share_an_address_are_not_held_up_by_each_others_sign_ins() {
    let server = Server::new();
    server.join(PAT, NOW);
    server.join(OWNER, NOW);
    let from = |address: &str, at| server.accounts.sign_in(address, PASSWORD, Some("192.0.2.1"), "Laptop", at);
    // Far more typos in one office than the address has free.
    let mut at = NOW;
    for turn in 0..19 {
        refused(401, from(&format!("typo{turn}@example.invalid"), at));
        at += 300_000;
    }
    assert!(from(PAT, at).is_ok());
    assert!(from(OWNER, at).is_ok());
}

#[test]
fn old_typos_from_a_shared_address_are_forgotten_after_a_day() {
    let server = Server::new();
    server.join(PAT, NOW);
    let from = |address: &str, at| server.accounts.sign_in(address, PASSWORD, Some("192.0.2.1"), "Laptop", at);
    // Two typos a day for ten days.
    for turn in 0..20 {
        refused(401, from(&format!("typo{turn}@example.invalid"), NOW + turn * DAY / 2));
    }
    let at = NOW + 10 * DAY;
    refused(401, from("typo@example.invalid", at));
    assert!(from(PAT, at).is_ok());
}

#[test]
fn somebody_who_keeps_guessing_does_not_keep_the_person_out() {
    let server = Server::new();
    server.join(PAT, NOW);
    let from = |source: &str, password: &str, at| server.accounts.sign_in(PAT, password, Some(source), "Laptop", at);
    let mut at = NOW;
    for _ in 0..20 {
        refused(401, from("198.51.100.9", "not the password", at));
        at += 300_000;
    }
    let last = at - 300_000;
    refused(429, from("198.51.100.9", PASSWORD, last));
    assert!(from("192.0.2.1", PASSWORD, last).is_ok());
}

#[test]
fn guesses_at_one_account_from_very_many_addresses_still_wait() {
    let server = Server::new();
    server.join(PAT, NOW);
    let from = |source: &str, password: &str| server.accounts.sign_in(PAT, password, Some(source), "Laptop", NOW);
    for turn in 0..1000 {
        refused(401, from(&format!("source {turn}"), "not the password"));
    }
    refused(429, from("192.0.2.1", PASSWORD));
}

#[test]
fn sessions_that_have_run_out_are_not_counted_as_ended() {
    let server = Server::new();
    server.join(PAT, NOW);
    assert_eq!(server.accounts.end_sessions(None, NOW + UNUSED_FOR).unwrap(), 0);
    assert_eq!(server.number("SELECT COUNT(*) FROM action_record WHERE kind='sign-out'"), 0);
}

#[test]
fn nothing_secret_can_be_read_in_the_database() {
    let server = Server::new();
    let code = server.accounts.link_code(PAT, NOW).unwrap();
    let unused = server.accounts.link_code(OWNER, NOW).unwrap();
    let token = server.use_code(&code, PASSWORD, NOW).unwrap().token;
    let short = server.accounts.device_code(&token, NOW).unwrap();
    // Somebody typed a password where the address goes.
    refused(401, server.sign_in("hunter2hunter2hunter2", "", NOW));
    let mut stored = fs::read(server.path()).unwrap();
    stored.extend(fs::read(server.dir.path().join("workspace.sqlite-wal")).unwrap_or_default());
    let holds = |secret: &str| stored.windows(secret.len()).any(|at| at == secret.as_bytes());
    assert!(holds(PAT), "the check reads the right file");
    let secret = |whole: &str| whole.split_once('.').unwrap().1.to_string();
    for hidden in [PASSWORD.to_string(), secret(&code), secret(&unused), secret(&token), "hunter2hunter2".into(), short.replace('-', ""), short] {
        assert!(!holds(&hidden), "{hidden}");
    }
}

#[test]
fn a_sign_in_and_a_switched_off_person_are_in_the_record() {
    let server = Server::new();
    server.join(PAT, NOW);
    server.sign_in(PAT, PASSWORD, NOW).unwrap();
    server.accounts.disable(PAT, NOW).unwrap();
    for (kind, rows) in [("sign-in link", 1), ("password", 1), ("sign-in", 2), ("account", 1)] {
        let sql = format!("SELECT COUNT(*) FROM action_record WHERE kind='{kind}' AND person='{PAT}'");
        assert_eq!(server.number(&sql), rows, "{kind}");
    }
}

#[test]
fn a_database_from_before_accounts_opens_with_everything_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.sqlite");
    let open = || Store::open(&path, Arc::new(Config::default())).unwrap();
    let store = open();
    store
        .write(|db| {
            db.execute_batch(
                "INSERT INTO accounts(address,name) VALUES('pat@example.invalid','Pat'); \
                 INSERT INTO workspaces(id,name,created) VALUES('w','Studio',1); \
                 INSERT INTO members(workspace,address,role) VALUES('w','pat@example.invalid','owner'); \
                 INSERT INTO entries VALUES('n','w','note','pat@example.invalid','private','{\"title\":\"Kept\"}',1,1,1); \
                 DROP TRIGGER sign_in_forgets; DROP TABLE credentials; DROP TABLE sessions; DROP TABLE join_codes; DROP TABLE device_codes; \
                 DROP TABLE server_settings; DROP TABLE sign_in_waits; DELETE FROM module_migrations WHERE name IN ('sign_in','sign_in_joins');",
            )?;
            Ok(())
        })
        .unwrap();
    drop(store);
    let store = open();
    let title = store.view("w", PAT, |c| Ok(c.find("n")?.text("title").to_string())).unwrap();
    assert_eq!(title, "Kept");
    let accounts = accounts(&store, 10);
    assert_eq!(accounts.people(NOW).unwrap().len(), 1);
    let code = accounts.link_code(PAT, NOW).unwrap();
    assert!(accounts.use_code(&code, Joining { password: PASSWORD, ..Joining::default() }, "Phone", NOW).is_ok());
    // A copy was made before the file was changed.
    assert!(fs::read_dir(dir.path().join("workspace.sqlite.backups")).unwrap().count() > 0);
}

#[test]
fn an_account_that_was_removed_and_made_again_inherits_nothing() {
    let server = Server::new();
    let owner = server.owner();
    let remove = |address: &str| {
        server
            .store
            .write(|db| {
                let review = account_removal::preview(db, address)?.as_object().cloned().unwrap();
                let confirmation = Confirmation { email: serde_json::from_value(address.into())?, review };
                account_removal::remove(db, &server.store.config, address, &confirmation)
            })
            .unwrap()
    };
    let old = server.join(PAT, NOW);
    let unused = server.accounts.link_code(PAT, NOW).unwrap();
    server.accounts.device_code(&old.token, NOW).unwrap();
    remove(PAT);
    for table in ["credentials", "sessions", "join_codes", "device_codes"] {
        let sql = format!("SELECT COUNT(*) FROM {table} WHERE account='{}'", old.person.account);
        assert_eq!(server.number(&sql), 0, "{table}");
    }
    server.accounts.link_code(PAT, NOW).unwrap();
    refused(401, server.accounts.session(&old.token, NOW));
    refused(401, server.sign_in(PAT, PASSWORD, NOW));
    refused(404, server.use_code(&unused, PASSWORD, NOW));
    // Nor does a new account get the server with the owner's address.
    remove(OWNER);
    assert!(!server.accounts.has_owner().unwrap());
    assert!(!server.join(OWNER, NOW).person.owner);
    refused(401, server.accounts.session(&owner.token, NOW));
}

#[test]
fn a_link_points_at_an_address_that_is_safe_to_send_a_password_to() {
    assert_eq!(link_address("https://mercury.example.com/", "a.b").unwrap(), "https://mercury.example.com/join#a.b");
    assert_eq!(link_address("http://localhost:8080", "a.b").unwrap(), "http://localhost:8080/join#a.b");
    for bad in ["http://mercury.example.com", "ftp://example.com", "https://a:b@example.com", "https://example.com/x", "nonsense"] {
        refused(422, link_address(bad, "a.b"));
    }
}
