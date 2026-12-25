//! Accounts of a server: passwords, one-time links and sessions.
//!
//! This is the whole interface for whatever lets people in. It decides who somebody is, never what
//! they may do: that who asks for a link or switches a person off is allowed to is the caller's rule.
//! A Mac on its own calls none of it. Every call takes the time, so that tests can move it.

use std::num::NonZeroU32;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac, pbkdf2};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use url::Url;

use crate::account_removal::DELETED;
use crate::actions::{self, Act};
use crate::error::{Error, Result, require, valid};
use crate::module::Module;
use crate::store::{Config, Store, exists, uid};
use crate::{handover, workspaces};

pub static MODULE: Module = Module {
    name: "sign_in",
    migrations: &[
        ("sign_in", include_str!("../migrations/sign_in.sql")),
        ("sign_in_proofs", include_str!("../migrations/sign_in_proofs.sql")),
        ("sign_in_copies", include_str!("../migrations/sign_in_copies.sql")),
        ("keys_ended", include_str!("../migrations/keys_ended.sql")),
        ("sign_in_wrong", include_str!("../migrations/sign_in_wrong.sql")),
        ("quiet", include_str!("../migrations/quiet.sql")),
        ("sign_in_joins", include_str!("../migrations/sign_in_joins.sql")),
    ],
    ..Module::NONE
};

/// How often a new password is hashed. Each stored password keeps its own count.
pub const ROUNDS: u32 = 600_000;
const METHOD: &str = "pbkdf2-sha256";
const SHORTEST: usize = 12;
/// In bytes. Anything longer is not a password somebody typed.
const LONGEST: usize = 1024;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// How long the first owner's link works.
pub const OWNER_LINK_FOR: i64 = HOUR;
/// How long every other link works.
pub const LINK_FOR: i64 = workspaces::INVITED_FOR;
/// A session ends after this long without use.
pub const UNUSED_FOR: i64 = 14 * DAY;
/// And after this long in any case.
pub const SESSION_FOR: i64 = 90 * DAY;
/// How long a short code for connecting a Mac works, and how often it may be typed wrong.
pub const DEVICE_CODE_FOR: i64 = 10 * 60_000;
const DEVICE_TRIES: u32 = 5;
/// The letters of such a code. 0, O, 1 and I are left out, so that nothing is misread.
const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// Last use is written down at most this often.
const NOTED_EVERY: i64 = 60_000;

/// Wrong tries that cost nothing, for one account from one address requests come from, and for one
/// such address whatever the account. Many people can share an address, so it gets more.
const FREE_PER_ACCOUNT: u32 = 3;
const FREE_PER_SOURCE: u32 = 10;
/// And for one account from everywhere together. One address alone, waiting as it must, makes about
/// 300 tries a day and stays below this.
const FREE_PER_ACCOUNT_ANYWHERE: u32 = 1000;
/// How long the lines about wrong passwords are kept.
const WRONG_KEPT: i64 = 90 * DAY;
/// The longest wait at the sign-in page. It does not rule out locking a person out there: several
/// addresses together can use up the account's own count, and so can anybody who tries from the
/// person's own address, or from any address when the caller names none. The way in then is a new
/// link. Whoever is signed in already confirms who they are by the count of their session.
const LONGEST_WAIT: i64 = 5 * 60_000;

const WRONG: &str = "That email and password don’t match.";
const NO_LINK: &str = "This link has been used or has run out. Ask for a new one.";
const CLAIMED: &str = "Somebody became the owner of this server while the file was on its way, so nothing was restored. \
    To replace what is here, run local-brain restore on the server.";
const LINK_OVER: &str = "The link ran out or was replaced while the file was on its way, so nothing was restored. \
    Run local-brain admin owner on the server for a new link and try again, or run local-brain restore there.";
const SIGNED_OUT: &str = "Sign in to continue.";
const SWITCHED_OFF: &str = "This person is switched off.";
const UNKNOWN: &str = "No account with that email.";
const NO_CODE: &str = "That code doesn’t work. Make a new one on a device that is signed in.";

/// One lifetime of one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    pub account: String,
    pub address: String,
    pub name: String,
    /// The owner of the server.
    pub owner: bool,
}

/// What a browser or an app keeps. `token` is given out here once and cannot be read back.
pub struct Signed {
    pub token: String,
    pub person: Person,
}

#[derive(Debug, Serialize)]
pub struct Session {
    pub id: String,
    pub person: Person,
    /// When the person last proved who they are, for changes that need a fresh sign-in.
    pub since: i64,
}

#[derive(Debug, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub since: i64,
    pub used: i64,
    /// May fetch the newest backup by itself.
    pub copies: bool,
}

/// Wrong passwords that were typed for one account in one hour.
#[derive(Debug, Clone, Serialize)]
pub struct Wrong {
    /// When the hour began.
    pub hour: i64,
    pub times: i64,
}

#[derive(Debug, Serialize)]
pub struct Listed {
    /// Names their folder on the server. Only whoever looks after the server needs it.
    #[serde(skip)]
    pub id: String,
    pub address: String,
    pub name: String,
    pub owner: bool,
    /// Has chosen a password.
    pub joined: bool,
    pub disabled: bool,
    pub sessions: i64,
    /// The latest first.
    pub wrong: Vec<Wrong>,
}

/// What the person typed when they opened a link. `address` counts for the first owner's link only:
/// every other link already belongs to somebody.
#[derive(Default)]
pub struct Joining<'a> {
    pub address: &'a str,
    pub name: &'a str,
    pub password: &'a str,
}

pub struct Accounts {
    store: Arc<Store>,
    rounds: NonZeroU32,
}

fn random() -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    let filled = SystemRandom::new().fill(&mut bytes);
    filled.map_err(|_| Error::new(500, "This computer can’t create a random key."))?;
    Ok(bytes)
}

/// The key under which a secret of one purpose is hashed. A hash made for one purpose fits no other.
fn key(purpose: &str) -> hmac::Key {
    hmac::Key::new(hmac::HMAC_SHA256, purpose.as_bytes())
}

/// A new `id.secret`, its id and the hash to keep.
fn mint(purpose: &str) -> Result<(String, String, Vec<u8>)> {
    let (id, secret) = (uid(), URL_SAFE_NO_PAD.encode(random()?));
    let hash = hmac::sign(&key(purpose), secret.as_bytes()).as_ref().to_vec();
    Ok((format!("{id}.{secret}"), id, hash))
}

/// Compares in constant time.
fn fits(purpose: &str, secret: &str, hash: &[u8]) -> bool {
    hmac::verify(&key(purpose), secret.as_bytes(), hash).is_ok()
}

fn subject(kind: &str, value: &str) -> Vec<u8> {
    digest::digest(&digest::SHA256, format!("{kind}:{value}").as_bytes()).as_ref().to_vec()
}

fn typed(address: &str) -> String {
    workspaces::address(address).unwrap_or_else(|_| address.trim().to_lowercase())
}

fn wait_after(failures: u32, free: u32) -> i64 {
    match failures.checked_sub(free) {
        None => 0,
        Some(over) => (1000i64 << over.min(20)).min(LONGEST_WAIT),
    }
}

fn failures(db: &Connection, subject: &[u8]) -> Result<(u32, i64)> {
    let sql = "SELECT failures,until FROM sign_in_waits WHERE subject=?";
    let found = db.query_row(sql, [subject], |r| Ok((r.get(0)?, r.get(1)?)));
    Ok(found.optional()?.unwrap_or_default())
}

/// Writes a count down. `at` stays when it began, so that it is forgotten a day later however many
/// tries follow. `about` names the account, so that a new password can clear its waits.
fn count(db: &Connection, subject: &[u8], about: &[u8], failures: u32, free: u32, now: i64) -> Result<()> {
    let until = now + wait_after(failures, free);
    db.execute(
        "INSERT INTO sign_in_waits VALUES(?,?,?,?,?) \
         ON CONFLICT(subject) DO UPDATE SET failures=excluded.failures, until=excluded.until",
        params![subject, about, failures, until, now],
    )?;
    Ok(())
}

/// A wait a try counts towards: its subject, the account it is about and what is free.
type Turn = (Vec<u8>, Vec<u8>, u32);

/// The waits of "confirm it is you" go by the session, so that what strangers type at the sign-in
/// page holds nobody up who is signed in. All sessions of an account share the large count.
fn confirm_turns(address: &str, session: &str) -> Vec<Turn> {
    let account = subject("account", address);
    vec![
        (subject("session", session), account.clone(), FREE_PER_ACCOUNT),
        (subject("confirm", address), account, FREE_PER_ACCOUNT_ANYWHERE),
    ]
}

/// The waits of a try at the sign-in page.
fn turns(address: &str, source: Option<&str>) -> Vec<Turn> {
    let account = subject("account", address);
    let Some(source) = source else {
        return vec![(account.clone(), account, FREE_PER_ACCOUNT)];
    };
    vec![
        (subject("source", source), Vec::new(), FREE_PER_SOURCE),
        (subject("pair", &format!("{address}\n{source}")), account.clone(), FREE_PER_ACCOUNT),
        (account.clone(), account, FREE_PER_ACCOUNT_ANYWHERE),
    ]
}

/// Sessions that have run out, of everybody.
fn forget_ended(db: &Connection, now: i64) -> Result<()> {
    db.execute("DELETE FROM sessions WHERE created<=? OR used<=?", params![now - SESSION_FOR, now - UNUSED_FOR])?;
    Ok(())
}

fn wrong_of(db: &Connection, account: &str, now: i64) -> Result<Vec<Wrong>> {
    let sql = "SELECT hour,times FROM sign_in_wrong WHERE account=? AND hour>? ORDER BY hour DESC";
    let found = db
        .prepare_cached(sql)?
        .query_map(params![account, now - WRONG_KEPT], |r| Ok(Wrong { hour: r.get(0)?, times: r.get(1)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// The account at this address now: its id and whether it is switched off.
fn account(db: &Connection, address: &str) -> Result<Option<(String, bool)>> {
    let sql = "SELECT a.instance,coalesce(c.disabled,0) FROM accounts a \
               LEFT JOIN credentials c ON c.account=a.instance WHERE a.address=?";
    Ok(db.query_row(sql, [address], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
}

/// What switching somebody off does, by hand and again after a restore of an older backup.
pub(crate) fn switch_off(db: &Connection, config: &Arc<Config>, account: &str, address: &str, at: i64) -> Result<()> {
    db.execute(
        "INSERT INTO credentials(account,disabled,keys_ended) VALUES(?,1,?) \
         ON CONFLICT(account) DO UPDATE SET disabled=1,keys_ended=excluded.keys_ended",
        params![account, at],
    )?;
    db.execute("DELETE FROM sessions WHERE account=?", [account])?;
    db.execute("DELETE FROM join_codes WHERE account=?", [account])?;
    handover::switched_off(db, config, address, at)?;
    record(db, address, "account", "Switched off", at)
}

fn owner(db: &Connection) -> Result<Option<String>> {
    let sql = "SELECT value FROM server_settings WHERE key='owner'";
    Ok(db.query_row(sql, [], |r| r.get(0)).optional()?)
}

fn person(db: &Connection, account: &str) -> Result<Person> {
    let owner = owner(db)?.as_deref() == Some(account);
    let sql = "SELECT address,name FROM accounts WHERE instance=?";
    Ok(db.query_row(sql, [account], |r| {
        Ok(Person { account: account.into(), address: r.get(0)?, name: r.get(1)?, owner })
    })?)
}

/// A row in the person's own record, inside the transaction that makes the change.
fn record(db: &Connection, address: &str, kind: &str, outcome: &str, now: i64) -> Result<()> {
    actions::append(db, address, &Act { kind, outcome, at: now, ..Act::default() })
}

/// A new session of this account, and the ended ones of everybody gone.
fn open_session(db: &Connection, account: &str, device: &str, now: i64) -> Result<Signed> {
    forget_ended(db, now)?;
    let (token, id, hash) = mint("session")?;
    let device: String = device.chars().take(200).collect();
    db.execute("INSERT INTO sessions VALUES(?,?,?,?,?,?)", params![id, hash, account, device, now, now])?;
    let person = person(db, account)?;
    record(db, &person.address, "sign-in", "Signed in", now)?;
    Ok(Signed { token, person })
}

/// Replaces every unused link of this account, or of the first owner when it is empty.
fn new_code(db: &Connection, account: &str, ends: i64) -> Result<String> {
    let (code, id, hash) = mint("link")?;
    db.execute("DELETE FROM join_codes WHERE account=?", [account])?;
    // Somebody who has no password yet joins with the link, and it is for the invitations open now. For
    // somebody who has one it sets a new password and accepts nothing: they answer in the app.
    let sql = "INSERT INTO join_codes(id,hash,account,ends,joins) SELECT ?1,?2,?3,?4,json_group_array(i.workspace) \
               FROM invitations i JOIN accounts a ON a.address=i.address WHERE a.instance=?3 \
               AND NOT EXISTS(SELECT 1 FROM credentials c WHERE c.account=?3 AND c.hash IS NOT NULL)";
    db.execute(sql, params![id, hash, account, ends])?;
    Ok(code)
}

/// The id of a link that still works, and whose it is.
fn link_of(db: &Connection, code: &str, now: i64) -> Result<(String, String)> {
    let (id, secret) = code.split_once('.').unwrap_or_default();
    let sql = "SELECT hash,account FROM join_codes WHERE id=? AND ends>?";
    let found: Option<(Vec<u8>, String)> =
        db.query_row(sql, params![id, now], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    match found.filter(|(hash, _)| fits("link", secret, hash)) {
        Some((_, account)) => Ok((id.into(), account)),
        None => Err(Error::new(404, NO_LINK)),
    }
}

/// The address a one-time link opens. The code stands after `#`, which a browser sends to no server.
pub fn link_address(server: &str, code: &str) -> Result<String> {
    Ok(format!("{}/join#{code}", server_address(server)?))
}

/// An address people can reach this server at: `https`, or `http` on this computer only.
pub fn server_address(address: &str) -> Result<String> {
    let url = Url::parse(address.trim()).ok().filter(|url| {
        let here = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        let safe = url.scheme() == "https" && url.host_str().is_some() || url.scheme() == "http" && here;
        let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
        safe && bare && url.username().is_empty() && url.password().is_none()
    });
    let url = url.ok_or_else(|| Error::new(422, "Give the server’s address, such as https://mercury.example.com."))?;
    Ok(url.origin().ascii_serialization())
}

impl Accounts {
    pub fn new(store: Arc<Store>) -> Self {
        Self::with_rounds(store, NonZeroU32::new(ROUNDS).expect("rounds"))
    }

    /// For tests. Everything that ships uses [`Accounts::new`].
    pub fn with_rounds(store: Arc<Store>, rounds: NonZeroU32) -> Self {
        Self { store, rounds }
    }

    /// A transaction that wakes no window: a stranger guessing must not make every screen reload.
    fn quietly<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.store.apart(|db| {
            db.execute_batch("BEGIN IMMEDIATE")?;
            let done = f(db).and_then(|value| {
                db.execute_batch("COMMIT")?;
                Ok(value)
            });
            if done.is_err() && !db.is_autocommit() {
                db.execute_batch("ROLLBACK")?;
            }
            done
        })
    }

    /// The server's address, as it was last given.
    pub fn address(&self) -> Result<Option<String>> {
        self.store.read(|db| {
            let sql = "SELECT value FROM server_settings WHERE key='address'";
            Ok(db.query_row(sql, [], |r| r.get(0)).optional()?)
        })
    }

    pub fn set_address(&self, address: &str) -> Result<()> {
        let address = server_address(address)?;
        self.quietly(|db| {
            db.execute("INSERT OR REPLACE INTO server_settings VALUES('address',?)", [&address])?;
            Ok(())
        })
    }

    pub fn has_owner(&self) -> Result<bool> {
        self.store.read(|db| Ok(owner(db)?.is_some()))
    }

    /// The link for the first owner. Refused once there is one.
    pub fn owner_code(&self, now: i64) -> Result<String> {
        self.store.write(|db| {
            require(owner(db)?.is_none(), 409, "This server already has an owner.")?;
            new_code(db, "", now + OWNER_LINK_FOR)
        })
    }

    /// A link with which the person at this address chooses a password: to join, or because they lost
    /// theirs. Makes the account when there is none.
    pub fn link_code(&self, address: &str, now: i64) -> Result<String> {
        let address = workspaces::address(address)?;
        self.store.write(|db| {
            workspaces::introduce(db, &address)?;
            let (account, disabled) = account(db, &address)?.ok_or_else(|| Error::new(404, UNKNOWN))?;
            require(!disabled, 403, SWITCHED_OFF)?;
            record(db, &address, "sign-in link", "Link made", now)?;
            new_code(db, &account, now + LINK_FOR)
        })
    }

    /// Whose link this is, without using it up. `None` is the link for the first owner.
    pub fn link_for(&self, code: &str, now: i64) -> Result<Option<Person>> {
        self.store.read(|db| {
            let (_, account) = link_of(db, code, now)?;
            if account.is_empty() {
                return Ok(None);
            }
            person(db, &account).map(Some)
        })
    }

    /// The workspaces a link was made to join.
    pub fn link_joins(&self, code: &str, now: i64) -> Result<Vec<String>> {
        self.store.read(|db| {
            let (id, _) = link_of(db, code, now)?;
            let joins: String = db.query_row("SELECT joins FROM join_codes WHERE id=?", [id], |r| r.get(0))?;
            Ok(serde_json::from_str(&joins)?)
        })
    }

    /// The last step of a restore that came over the link for a new server's first owner: `take`
    /// puts it into effect and the link is used up, in one step that nobody can claim the server in
    /// between. Somebody who claimed it while the file arrived keeps it.
    pub fn use_for_restore(&self, code: &str, now: i64, take: impl FnOnce() -> Result<()>) -> Result<()> {
        self.store.write(|db| {
            require(owner(db)?.is_none(), 409, CLAIMED)?;
            let (id, account) = link_of(db, code, now).map_err(|_| Error::new(409, LINK_OVER))?;
            require(account.is_empty(), 409, LINK_OVER)?;
            db.execute("DELETE FROM join_codes WHERE id=?", [id])?;
            take()
        })
    }

    /// Uses a link once: sets the password, ends every earlier session of that person and signs in.
    pub fn use_code(&self, code: &str, joining: Joining, device: &str, now: i64) -> Result<Signed> {
        let (_, account_of_link) = self.store.read(|db| link_of(db, code, now))?;
        // Everything that can be wrong is said before the link is used up.
        let first = account_of_link.is_empty();
        let address = if first { workspaces::address(joining.address)? } else { String::new() };
        let password = joining.password;
        let name = joining.name.trim();
        valid(name.chars().count() <= 80, "Choose a name of up to 80 characters.")?;
        let (salt, hash) = self.hashed(password)?;

        self.store.write(|db| {
            // Again, because somebody may have used it while the password was hashed.
            let (id, mut account_id) = link_of(db, code, now)?;
            db.execute("DELETE FROM join_codes WHERE id=?", [id])?;
            if first {
                require(owner(db)?.is_none(), 409, "This server already has an owner.")?;
                workspaces::introduce(db, &address)?;
                account_id = account(db, &address)?.ok_or_else(|| Error::new(404, UNKNOWN))?.0;
                db.execute("INSERT INTO server_settings VALUES('owner',?)", [&account_id])?;
            }
            let who = person(db, &account_id)?;
            require(!account(db, &who.address)?.is_some_and(|(_, disabled)| disabled), 403, SWITCHED_OFF)?;
            if !name.is_empty() {
                let sql = "UPDATE accounts SET name=?,revision=revision+1 WHERE instance=?";
                db.execute(sql, params![name, account_id])?;
            }
            self.keep_password(db, &account_id, &salt, &hash)?;
            db.execute("DELETE FROM sessions WHERE account=?", [&account_id])?;
            db.execute("DELETE FROM sign_in_waits WHERE about=?", [subject("account", &who.address)])?;
            record(db, &who.address, "password", "Password set", now)?;
            open_session(db, &account_id, device, now)
        })
    }

    /// Counts the try before the password is looked at, so that many at once get no further than one.
    /// Returns what each subject of [`turns`] stood at before.
    fn take_turn(&self, turns: &[Turn], now: i64) -> Result<Vec<(u32, i64)>> {
        self.quietly(|db| {
            db.execute("DELETE FROM sign_in_waits WHERE at<=?", [now - DAY])?;
            let mut before = Vec::new();
            for (subject, about, free) in turns {
                let (failed, until) = failures(db, subject)?;
                if now < until {
                    let seconds = (until - now + 999) / 1000;
                    return Err(Error::new(429, format!("Too many tries. Try again in {seconds} s.")));
                }
                count(db, subject, about, failed.saturating_add(1), *free, now)?;
                before.push((failed, until));
            }
            Ok(before)
        })
    }

    /// Refuses a request from `source` while wrong keys of AI tools from there make it wait. The
    /// waits are those of wrong passwords, counted apart, so that a tool with an old key does not
    /// keep anybody from signing in.
    pub fn key_turn(&self, source: &str, now: i64) -> Result<()> {
        let (_, until) = self.store.read(|db| failures(db, &subject("key", source)))?;
        let seconds = (until - now + 999) / 1000;
        require(now >= until, 429, &format!("Too many unknown keys came from this address. Try again in {seconds} s."))
    }

    /// Counts a key from `source` that is nobody's.
    pub fn wrong_key(&self, source: &str, now: i64) -> Result<()> {
        let subject = subject("key", source);
        self.quietly(|db| {
            db.execute("DELETE FROM sign_in_waits WHERE at<=?", [now - DAY])?;
            let (failed, _) = failures(db, &subject)?;
            count(db, &subject, &[], failed.saturating_add(1), FREE_PER_SOURCE, now)
        })
    }

    /// Signs in with a password. An unknown address, a wrong password and a person who is switched off
    /// get the same answer after the same work. `source` is where the request came from, when the
    /// caller can trust what it was told. Give it whenever it is known: without it, anybody who knows
    /// an address can keep that person waiting.
    pub fn sign_in(&self, address: &str, password: &str, source: Option<&str>, device: &str, now: i64) -> Result<Signed> {
        let address = typed(address);
        self.proven(&address, password, &turns(&address, source), now, |db, account| open_session(db, account, device, now))
    }

    /// Asks whoever holds `token` for their password again and makes their session fresh. Wrong tries
    /// of this session wait; those of the sign-in page do not count here.
    pub fn confirm(&self, token: &str, password: &str, now: i64) -> Result<()> {
        let session = self.session(token, now)?;
        let address = typed(&session.person.address);
        self.proven(&address, password, &confirm_turns(&address, &session.id), now, |db, account| {
            let same = account == session.person.account
                && exists(db, "SELECT 1 FROM sessions WHERE id=?", [&session.id])?;
            require(same, 401, SIGNED_OUT)?;
            db.execute("INSERT OR REPLACE INTO session_proofs VALUES(?,?)", params![session.id, now])?;
            record(db, &session.person.address, "sign-in", "Confirmed who they are", now)
        })
    }

    /// A new password for whoever holds `token`. Their other sessions, unused links and codes end.
    pub fn set_password(&self, token: &str, password: &str, now: i64) -> Result<()> {
        let session = self.session(token, now)?;
        let (salt, hash) = self.hashed(password)?;
        self.store.write(|db| {
            require(exists(db, "SELECT 1 FROM sessions WHERE id=?", [&session.id])?, 401, SIGNED_OUT)?;
            let account = &session.person.account;
            self.keep_password(db, account, &salt, &hash)?;
            db.execute("DELETE FROM sessions WHERE account=? AND id!=?", params![account, session.id])?;
            db.execute("DELETE FROM join_codes WHERE account=?", [account])?;
            db.execute("DELETE FROM device_codes WHERE account=?", [account])?;
            db.execute("DELETE FROM sign_in_waits WHERE about=?", [subject("account", &session.person.address)])?;
            record(db, &session.person.address, "password", "Password changed", now)
        })
    }

    /// Everything else about the account's sign-in stays, such as when its keys ended.
    fn keep_password(&self, db: &Connection, account: &str, salt: &[u8], hash: &[u8]) -> Result<()> {
        db.execute(
            "INSERT INTO credentials(account,method,rounds,salt,hash) VALUES(?,?,?,?,?) \
             ON CONFLICT(account) DO UPDATE SET \
             method=excluded.method,rounds=excluded.rounds,salt=excluded.salt,hash=excluded.hash",
            params![account, METHOD, self.rounds.get(), salt, hash],
        )?;
        Ok(())
    }

    fn hashed(&self, password: &str) -> Result<([u8; 32], [u8; 32])> {
        let long = password.chars().count() >= SHORTEST && password.len() <= LONGEST;
        valid(long, "Choose a password of 12 characters or more.")?;
        let salt = random()?;
        let mut hash = [0; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, self.rounds, &salt, password.as_bytes(), &mut hash);
        Ok((salt, hash))
    }

    /// Checks a password and, when it is right, does `then` in the transaction that clears the waits.
    fn proven<T>(
        &self,
        address: &str,
        password: &str,
        turns: &[Turn],
        now: i64,
        then: impl FnOnce(&Connection, &str) -> Result<T>,
    ) -> Result<T> {
        let before = self.take_turn(turns, now)?;
        let found = self.store.read(|db| {
            let sql = "SELECT c.account,c.rounds,c.salt,c.hash,c.disabled FROM accounts a \
                       JOIN credentials c ON c.account=a.instance WHERE a.address=? AND c.method=?";
            let row = db.query_row(sql, params![address, METHOD], |r| {
                let secret: (Option<Vec<u8>>, Option<Vec<u8>>) = (r.get(2)?, r.get(3)?);
                Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, secret, r.get::<_, bool>(4)?))
            });
            Ok(row.optional()?)
        })?;
        let password = if password.len() <= LONGEST { password.as_bytes() } else { &[] };
        let known = found.and_then(|(account, rounds, (salt, hash), disabled)| {
            Some((account, NonZeroU32::new(rounds)?, salt?, hash?, disabled))
        });
        let Some((account_id, rounds, salt, hash, disabled)) = known else {
            // The same work as for a real person, so that the time says nothing about who exists.
            let _ = pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, self.rounds, &[0; 32], password, &[0; 32]);
            self.wrong("", now)?;
            return Err(Error::new(401, WRONG));
        };
        let right = pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, password, &hash).is_ok();
        if !right {
            self.wrong(&account_id, now)?;
        }
        require(right && !disabled, 401, WRONG)?;
        self.store.write(|db| {
            // Switched off, removed or given a new password while the old one was checked.
            let sql = "SELECT 1 FROM credentials WHERE account=? AND disabled=0 AND salt=?";
            require(exists(db, sql, params![account_id, salt])?, 401, WRONG)?;
            // The account's own counts start again. From a shared address only this try is taken back,
            // or one account of their own would clear a guesser's count.
            for ((subject, about, _), (failed_before, until_before)) in turns.iter().zip(before) {
                if !about.is_empty() {
                    db.execute("DELETE FROM sign_in_waits WHERE subject=?", [subject])?;
                    continue;
                }
                // As it was before this try, unless others have come from there since.
                let (failed, until) = failures(db, subject)?;
                let (failed, until) = match failed == failed_before + 1 {
                    true => (failed_before, until_before),
                    false => (failed.saturating_sub(1), until),
                };
                let sql = "UPDATE sign_in_waits SET failures=?,until=? WHERE subject=?";
                db.execute(sql, params![failed, until, subject])?;
                db.execute("DELETE FROM sign_in_waits WHERE subject=? AND failures=0", [subject])?;
            }
            then(db, &account_id)
        })
    }

    /// Writes down that a wrong password was typed, in the line of its hour. Never the word.
    fn wrong(&self, account: &str, now: i64) -> Result<()> {
        self.quietly(|db| {
            db.execute("DELETE FROM sign_in_wrong WHERE hour<=?", [now - WRONG_KEPT])?;
            let sql = "INSERT INTO sign_in_wrong VALUES(?,?,1) ON CONFLICT(account,hour) DO UPDATE SET times=times+1";
            db.execute(sql, params![account, now - now.rem_euclid(HOUR)])?;
            Ok(())
        })
    }

    /// The wrong passwords of one account, the latest hour first.
    pub fn wrong_passwords(&self, account: &str, now: i64) -> Result<Vec<Wrong>> {
        self.store.read(|db| wrong_of(db, account, now))
    }

    /// A short code, such as `K7QM-2HXP`, for somebody who is signed in to type on a Mac. It takes the
    /// place of their earlier one and lasts no longer than the session that made it.
    pub fn device_code(&self, token: &str, now: i64) -> Result<String> {
        let session = self.session(token, now)?;
        // 32 letters, so each random byte picks one of them evenly.
        let code: String = random()?[..8].iter().map(|b| char::from(LETTERS[usize::from(b % 32)])).collect();
        let (id, secret) = code.split_at(4);
        let hash = hmac::sign(&key("device"), secret.as_bytes()).as_ref().to_vec();
        self.store.write(|db| {
            let sql = "DELETE FROM device_codes WHERE account=? OR ends<=?";
            db.execute(sql, params![session.person.account, now])?;
            let sql = "INSERT INTO device_codes VALUES(?,?,?,?,?,0)";
            db.execute(sql, params![id, hash, session.person.account, session.id, now + DEVICE_CODE_FOR])?;
            record(db, &session.person.address, "sign-in code", "Code made", now)
        })?;
        Ok(format!("{id}-{secret}"))
    }

    /// Signs a Mac in with such a code, once. The first half of a code finds it and the second half is
    /// the secret: after five wrong ones the code is gone.
    pub fn use_device_code(&self, code: &str, device: &str, now: i64) -> Result<Signed> {
        let code: String = code.chars().filter(char::is_ascii_alphanumeric).take(9).collect();
        let code = code.to_ascii_uppercase();
        let (id, secret) = code.split_at_checked(4).unwrap_or_default();
        // A wrong try has to stay written down, so refusing comes after the transaction.
        let signed = self.store.write(|db| {
            let sql = "SELECT d.hash,d.account,coalesce(p.at,s.created) FROM device_codes d \
                       JOIN sessions s ON s.id=d.session LEFT JOIN session_proofs p ON p.session=s.id \
                       WHERE d.id=? AND d.ends>?";
            let found: Option<(Vec<u8>, String, i64)> =
                db.query_row(sql, params![id, now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
            let Some((hash, account_id, proven)) = found else {
                return Ok(None);
            };
            if !fits("device", secret, &hash) {
                db.execute("UPDATE device_codes SET tries=tries+1 WHERE id=?", [id])?;
                db.execute("DELETE FROM device_codes WHERE id=? AND tries>=?", params![id, DEVICE_TRIES])?;
                return Ok(None);
            }
            db.execute("DELETE FROM device_codes WHERE id=?", [id])?;
            let signed = open_session(db, &account_id, device, now)?;
            // Nobody typed a password here: the new session is as fresh as the one that made the code.
            let session = signed.token.split_once('.').unwrap_or_default().0;
            db.execute("INSERT INTO session_proofs VALUES(?,?)", params![session, proven])?;
            Ok(Some(signed))
        })?;
        signed.ok_or_else(|| Error::new(404, NO_CODE))
    }

    /// Who holds this token, while the session lasts. Ask again for anything that stays open.
    pub fn session(&self, token: &str, now: i64) -> Result<Session> {
        let (id, secret) = token.split_once('.').unwrap_or_default();
        let (session, used) = self.store.read(|db| {
            let sql = "SELECT s.hash,s.account,coalesce(p.at,s.created),s.used FROM sessions s \
                       LEFT JOIN session_proofs p ON p.session=s.id \
                       JOIN accounts a ON a.instance=s.account \
                       LEFT JOIN credentials c ON c.account=s.account \
                       WHERE s.id=? AND s.created>? AND s.used>? AND coalesce(c.disabled,0)=0";
            let row = db
                .query_row(sql, params![id, now - SESSION_FOR, now - UNUSED_FOR], |r| {
                    Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                })
                .optional()?;
            let found = row.filter(|(hash, ..)| fits("session", secret, hash));
            let (_, account, since, used) = found.ok_or_else(|| Error::new(401, SIGNED_OUT))?;
            Ok((Session { id: id.into(), person: person(db, &account)?, since }, used))
        })?;
        // Noting the use is best effort: a disk that is full signs nobody out.
        if now - used >= NOTED_EVERY
            && let Err(error) = self.quietly(|db| {
                db.execute("UPDATE sessions SET used=? WHERE id=?", params![now, session.id])?;
                Ok(())
            })
        {
            tracing::warn!("the last use of a sign-in was not noted: {}", error.message);
        }
        Ok(session)
    }

    /// Whether the session with this id still counts. Asks nothing of a token and notes no use.
    pub fn alive(&self, id: &str, now: i64) -> Result<bool> {
        Ok(self.since(id, now)?.is_some())
    }

    /// When the person of a session that still counts last proved who they are.
    pub fn since(&self, id: &str, now: i64) -> Result<Option<i64>> {
        self.store.read(|db| {
            let sql = "SELECT coalesce(p.at,s.created) FROM sessions s JOIN accounts a ON a.instance=s.account \
                       LEFT JOIN session_proofs p ON p.session=s.id \
                       LEFT JOIN credentials c ON c.account=s.account \
                       WHERE s.id=? AND s.created>? AND s.used>? AND coalesce(c.disabled,0)=0";
            let found = db.query_row(sql, params![id, now - SESSION_FOR, now - UNUSED_FOR], |r| r.get(0));
            Ok(found.optional()?)
        })
    }

    /// The live sessions of one account, the latest used first.
    pub fn sessions(&self, account: &str, now: i64) -> Result<Vec<Device>> {
        self.store.read(|db| {
            let sql = "SELECT id,device,created,used,EXISTS(SELECT 1 FROM session_copies c WHERE c.session=sessions.id) \
                       FROM sessions WHERE account=? AND created>? AND used>? ORDER BY used DESC,created DESC";
            let devices = db
                .prepare(sql)?
                .query_map(params![account, now - SESSION_FOR, now - UNUSED_FOR], |r| {
                    Ok(Device { id: r.get(0)?, name: r.get(1)?, since: r.get(2)?, used: r.get(3)?, copies: r.get(4)? })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(devices)
        })
    }

    /// Lets this session fetch the newest backup from now on, also when nobody is there to prove who
    /// they are. That the person may, and that they have just proven it, is the caller's rule.
    pub fn allow_copies(&self, session: &Session, now: i64) -> Result<()> {
        self.store.write(|db| {
            require(exists(db, "SELECT 1 FROM sessions WHERE id=?", [&session.id])?, 401, SIGNED_OUT)?;
            db.execute("INSERT OR REPLACE INTO session_copies VALUES(?,?)", params![session.id, now])?;
            record(db, &session.person.address, "setting", "A device may fetch the backups by itself", now)
        })
    }

    /// Takes that right away from one session of this person. The session itself stays.
    pub fn stop_copies(&self, person: &Person, id: &str, now: i64) -> Result<()> {
        self.store.write(|db| {
            let sql = "DELETE FROM session_copies WHERE session IN (SELECT id FROM sessions WHERE id=? AND account=?)";
            if db.execute(sql, params![id, person.account])? == 0 {
                return Ok(());
            }
            record(db, &person.address, "setting", "A device may no longer fetch the backups by itself", now)
        })
    }

    pub fn keeps_copies(&self, id: &str) -> Result<bool> {
        self.store.read(|db| exists(db, "SELECT 1 FROM session_copies WHERE session=?", [id]))
    }

    /// Ends one session of this person, which may be the one that asks.
    pub fn end_session(&self, person: &Person, id: &str, now: i64) -> Result<()> {
        self.store.write(|db| {
            let ended = db.execute("DELETE FROM sessions WHERE id=? AND account=?", params![id, person.account])?;
            require(ended == 1, 404, "This device is already signed out.")?;
            record(db, &person.address, "sign-out", "One device signed out", now)
        })
    }

    /// Ends the sessions of one person, or of everybody, and says how many there were. For one person
    /// this is "sign out everywhere", after a lost device: their unused links end too and their
    /// password stops working, so they choose a new one with a new link.
    pub fn end_sessions(&self, address: Option<&str>, now: i64) -> Result<usize> {
        self.end(address, None, now)
    }

    /// [`Self::end_sessions`] for one address, asked by a signed-in person: `account` and `session`
    /// are theirs. Asked for their own address, this session and their password stay.
    pub fn end_sessions_from(&self, address: &str, account: &str, session: &str, now: i64) -> Result<usize> {
        self.end(Some(address), Some((account, session)), now)
    }

    fn end(&self, address: Option<&str>, asking: Option<(&str, &str)>, now: i64) -> Result<usize> {
        let address = address.map(typed);
        self.store.write(|db| {
            let of_one = match &address {
                Some(address) => Some(account(db, address)?.ok_or_else(|| Error::new(404, UNKNOWN))?.0),
                None => None,
            };
            let kept = asking.filter(|(account, _)| of_one.as_deref() == Some(*account)).map(|(_, session)| session);
            // Those that had run out already are not ended by this, nor counted.
            forget_ended(db, now)?;
            let sql = "SELECT DISTINCT a.address FROM accounts a LEFT JOIN sessions s ON s.account=a.instance \
                       WHERE CASE WHEN ?1 IS NULL THEN s.id IS NOT NULL ELSE a.instance=?1 END";
            let people = db
                .prepare(sql)?
                .query_map([&of_one], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut ended = 0;
            for who in people {
                let sql = "DELETE FROM sessions WHERE account=(SELECT instance FROM accounts WHERE address=?) AND id IS NOT ?";
                ended += db.execute(sql, params![who, kept])?;
                let what = if kept.is_some() { "Signed out every other device" } else { "Signed out everywhere" };
                record(db, &who, "sign-out", what, now)?;
            }
            // Keys for AI tools end with this too, also for those who have no session just now.
            db.execute("UPDATE credentials SET keys_ended=?1 WHERE ?2 IS NULL OR account=?2", params![now, of_one])?;
            if of_one.is_none() {
                let everybody = db
                    .prepare("SELECT address FROM accounts")?
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for who in everybody {
                    record(db, &who, "disconnect", "Keys for AI tools ended", now)?;
                }
            }
            if let Some(account_id) = &of_one {
                db.execute("DELETE FROM join_codes WHERE account=?", [account_id])?;
                if kept.is_none() {
                    let sql = "UPDATE credentials SET method='',rounds=0,salt=NULL,hash=NULL WHERE account=?";
                    db.execute(sql, [account_id])?;
                }
            }
            Ok(ended)
        })
    }

    /// Switches a person off: no sign-in, no session, no link. Their runs and schedules stop, and what
    /// is private to them is deleted [`handover::KEPT`] later. Their connected apps are the host's to end.
    pub fn disable(&self, address: &str, now: i64) -> Result<()> {
        let address = typed(address);
        self.store.write(|db| {
            let (account_id, _) = account(db, &address)?.ok_or_else(|| Error::new(404, UNKNOWN))?;
            require(owner(db)?.as_ref() != Some(&account_id), 422, "The server’s owner can’t be switched off.")?;
            switch_off(db, &self.store.config, &account_id, &address, now)
        })
    }

    /// Lets a person who was switched off in again, with the password they had. Their sessions and
    /// links stay gone.
    pub fn enable(&self, address: &str, now: i64) -> Result<()> {
        let address = typed(address);
        self.store.write(|db| {
            let (account_id, disabled) = account(db, &address)?.ok_or_else(|| Error::new(404, UNKNOWN))?;
            require(disabled, 409, "This person is not switched off.")?;
            db.execute("UPDATE credentials SET disabled=0 WHERE account=?", [&account_id])?;
            handover::switched_on(db, &self.store.config, &address, now)?;
            record(db, &address, "account", "Switched on", now)
        })
    }

    /// The addresses of the people who are switched off.
    pub fn switched_off(&self) -> Result<Vec<String>> {
        self.store.read(|db| {
            let sql = "SELECT a.address FROM credentials c JOIN accounts a ON a.instance=c.account WHERE c.disabled=1";
            let found = db.prepare_cached(sql)?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            Ok(found)
        })
    }

    /// Everybody with an account, in the order the accounts were made.
    pub fn people(&self, now: i64) -> Result<Vec<Listed>> {
        self.store.read(|db| {
            let owner = owner(db)?;
            let sql = "SELECT a.instance,a.address,a.name,c.hash IS NOT NULL,coalesce(c.disabled,0), \
                       (SELECT COUNT(*) FROM sessions s WHERE s.account=a.instance AND s.created>?2 AND s.used>?3) \
                       FROM accounts a LEFT JOIN credentials c ON c.account=a.instance \
                       WHERE a.address!=?1 ORDER BY a.rowid";
            let people = db
                .prepare(sql)?
                .query_map(params![DELETED, now - SESSION_FOR, now - UNUSED_FOR], |r| {
                    let id: String = r.get(0)?;
                    Ok(Listed {
                        owner: owner.as_ref() == Some(&id),
                        id,
                        address: r.get(1)?,
                        name: r.get(2)?,
                        joined: r.get(3)?,
                        disabled: r.get(4)?,
                        sessions: r.get(5)?,
                        wrong: Vec::new(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let people = people.into_iter().map(|mut person| {
                if let Some((account_id, _)) = account(db, &person.address)? {
                    person.wrong = wrong_of(db, &account_id, now)?;
                }
                Ok(person)
            });
            people.collect()
        })
    }
}
