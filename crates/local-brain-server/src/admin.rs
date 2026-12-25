//! `local-brain admin`: what whoever runs a server does on its console. It works on the data folder,
//! also while the server runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Subcommand};
use crew_core::keep::server;
use crew_core::sign_in::{Accounts, link_address, server_address};
use crate::door;
use crew_core::{Config, Error, Result, Store, now, require, valid};

#[derive(Args, Debug)]
pub struct Admin {
    #[command(subcommand)]
    task: Task,
}

#[derive(Args, Debug)]
struct Data {
    /// The server's data folder
    #[arg(long, value_name = "DIR")]
    data: PathBuf,
}

#[derive(Args, Debug)]
struct Linked {
    #[command(flatten)]
    data: Data,
    /// The address people reach the server at. Needed once
    #[arg(long, value_name = "URL")]
    public_url: Option<String>,
}

#[derive(Subcommand, Debug)]
enum Task {
    /// Print the one-time link that makes the first owner
    Owner(Linked),
    /// Print a one-time link with which a person chooses a new password
    Link {
        email: String,
        #[command(flatten)]
        linked: Linked,
    },
    /// List everybody with an account
    People(Data),
    /// Switch a person off and sign them out
    Disable {
        email: String,
        #[command(flatten)]
        data: Data,
    },
    /// Let a person who was switched off sign in again
    Enable {
        email: String,
        #[command(flatten)]
        data: Data,
    },
    /// End every session. With an address: sign that person out everywhere and ask for a new password
    SignOutAll {
        email: Option<String>,
        #[command(flatten)]
        data: Data,
    },
}

/// Only the first owner's link may start a new data folder, so that a mistyped one is noticed.
fn accounts(data: &Path, may_start: bool) -> Result<Accounts> {
    let file = data.join("workspace.sqlite");
    valid(data.is_dir(), "The data folder does not exist. Check --data.")?;
    valid(may_start || file.is_file(), "There is no workspace in the data folder. Check --data.")?;
    // Nothing here needs the key. Without it the check values of the record of actions stay unread.
    let _ = secret();
    Ok(Accounts::new(Store::open(file, Arc::new(Config::default()))?))
}

/// The server's address: the one given, or else the one remembered. A given one is remembered only
/// once its link has been made, so that a refused command changes nothing.
fn server(accounts: &Accounts, given: Option<&str>) -> Result<String> {
    if let Some(given) = given {
        return server_address(given);
    }
    let missing = "Say the server’s address with --public-url https://mercury.example.com.";
    accounts.address()?.ok_or_else(|| Error::new(422, missing))
}

/// What to print. A link is shown here and nowhere else: only its hash is kept.
fn answer(task: Task) -> Result<String> {
    Ok(match task {
        Task::Owner(linked) => {
            let accounts = accounts(&linked.data.data, true)?;
            let server = server(&accounts, linked.public_url.as_deref())?;
            let link = link_address(&server, &accounts.owner_code(now())?)?;
            accounts.set_address(&server)?;
            format!("Open this link within one hour to become the owner of this server:\n{link}")
        }
        Task::Link { email, linked } => {
            let accounts = accounts(&linked.data.data, false)?;
            let server = server(&accounts, linked.public_url.as_deref())?;
            let known = accounts.people(now())?;
            let email = email.trim().to_lowercase();
            require(known.iter().any(|p| p.address == email), 404, "No account with that email.")?;
            let link = link_address(&server, &accounts.link_code(&email, now())?)?;
            accounts.set_address(&server)?;
            format!("Open this link within 7 days to choose a password for {email}:\n{link}")
        }
        Task::People(data) => {
            let people = accounts(&data.data, false)?.people(now())?;
            let lines: Vec<_> = people
                .into_iter()
                .map(|p| {
                    // Mercury does not delete this folder. Whoever looks after the server can, once they know its name.
                    let notes = format!("people/{}", p.id);
                    let state: String = match (p.disabled, p.joined) {
                        (true, _) if data.data.join(&notes).is_dir() => format!("switched off, notes in {notes}"),
                        (true, _) => "switched off".into(),
                        (false, false) => "no password yet".into(),
                        (false, true) => format!("signed in on {}", p.sessions),
                    };
                    let owner = if p.owner { "owner, " } else { "" };
                    format!("{}\t{}\t{owner}{state}", p.address, p.name)
                })
                .collect();
            if lines.is_empty() { "Nobody has an account yet.".into() } else { lines.join("\n") }
        }
        Task::Disable { email, data } => {
            accounts(&data.data, false)?.disable(&email, now())?;
            format!("{} is switched off and signed out.", email.trim().to_lowercase())
        }
        Task::Enable { email, data } => {
            accounts(&data.data, false)?.enable(&email, now())?;
            format!("{} can sign in again.", email.trim().to_lowercase())
        }
        Task::SignOutAll { email, data } => {
            let ended = accounts(&data.data, false)?.end_sessions(email.as_deref(), now())?;
            match email {
                None => format!("Sessions ended: {ended}"),
                Some(email) => {
                    let email = email.trim().to_lowercase();
                    format!("Sessions ended: {ended}\n{email} has to choose a new password: run admin link {email}.")
                }
            }
        }
    })
}

// ---- Backups ----

#[derive(Args, Debug)]
pub struct Backup {
    #[command(subcommand)]
    task: BackupTask,
}

#[derive(Subcommand, Debug)]
enum BackupTask {
    /// Make a backup now. The server may be running
    Now(Data),
    /// List the backups in the data folder
    List(Data),
    /// Restore the newest backup into an empty folder, open it and count
    Verify(Data),
}

#[derive(Args, Debug)]
pub struct Restore {
    /// The backup file
    file: PathBuf,
    /// The server's data folder
    #[arg(long, value_name = "DIR")]
    data: PathBuf,
}

/// The key of the server. From here on this command seals and opens with it, as the server does: not
/// with the Keychain of whoever types it, nor with a key file of its own.
fn secret() -> Result<String> {
    let secret = door::secret(std::env::var("MERCURY_SECRET_KEY").ok())?;
    guard::secrets::use_master_key(&secret);
    Ok(secret)
}

fn count_line(counts: &server::Counts) -> String {
    format!(
        "People: {}, notes: {}, chats: {}, files: {}",
        counts.people, counts.notes, counts.chats, counts.files
    )
}

/// What a backup could not take, under the line that says it was made or checked.
fn missing_lines<'a>(missing: impl Iterator<Item = &'a str>) -> String {
    missing.map(|line| format!("\nNot in the backup. {line}")).collect()
}

fn day(at: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at).unwrap_or_default().format("%Y-%m-%d %H:%M UTC").to_string()
}

fn backed_up(task: BackupTask) -> Result<String> {
    Ok(match task {
        BackupTask::Now(data) => {
            let made = server::make(&data.data, &secret()?, now())?;
            let missing = missing_lines(made.missing.iter().map(String::as_str));
            format!("Made backups/{} ({} bytes). {}{missing}", made.name, made.size, count_line(&made.counts))
        }
        BackupTask::List(data) => {
            valid(data.data.is_dir(), "The data folder does not exist. Check --data.")?;
            let status = server::status(&data.data)?;
            let listed = status["backups"].as_array().cloned().unwrap_or_default();
            let lines: Vec<_> = listed
                .iter()
                .map(|b| {
                    let made = day(b["made"].as_i64().unwrap_or(0));
                    format!("{made}\t{} bytes\t{}", b["size"], b["name"].as_str().unwrap_or(""))
                })
                .collect();
            if lines.is_empty() { "There is no backup yet.".into() } else { lines.join("\n") }
        }
        BackupTask::Verify(data) => {
            let counts = server::verify(&data.data, &secret()?, None, now())?;
            let status = server::status(&data.data)?;
            let missing = status["checked"]["missing"].as_array().into_iter().flatten();
            let missing = missing_lines(missing.filter_map(|line| line.as_str()));
            let counts = count_line(&counts);
            format!("The newest backup was restored into an empty folder and opened. {counts}{missing}")
        }
    })
}

/// The backup key is typed, or comes from `MERCURY_BACKUP_KEY`: never from the command line, which
/// others on the machine can read.
fn backup_key() -> Result<String> {
    if let Ok(key) = std::env::var("MERCURY_BACKUP_KEY") {
        return Ok(key);
    }
    eprintln!("Type the backup key and press Return:");
    let mut key = String::new();
    std::io::stdin().read_line(&mut key).map_err(|_| Error::new(422, "The backup key could not be read."))?;
    Ok(key)
}

fn put_back(restore: Restore) -> Result<String> {
    let secret = secret()?;
    // Refused while a server has the folder.
    let _held = door::hold(&restore.data)?;
    workspace_core::state::use_dir(restore.data.join("state"));
    let restored = server::prepare(&restore.data, &secret, &restore.file, &backup_key()?, now())?;
    server::apply(&restore.data)?;
    let mut said = format!(
        "Restored. {}. Left out because it was deleted since: {}.\nEverybody signs in again. The backup key you \
         used is the backup key of this server. Schedules rest until the owner presses Start the schedules on \
         This server. Keys for AI tools, public pages, web addresses of schedules, invite links and codes have \
         to be made again. What was there before is in before-restore/.",
        count_line(&restored.counts),
        restored.deleted
    );
    if restored.older_passwords {
        said.push_str(
            "\nSome passwords are those of the day of the backup, so one that was changed or taken back since works \
             again. Send that person a new link: local-brain admin link EMAIL.",
        );
    }
    for line in &restored.missing {
        said.push_str("\nNot brought back: ");
        said.push_str(line);
    }
    Ok(said)
}

pub fn backup(backup: Backup) -> std::result::Result<(), String> {
    println!("{}", backed_up(backup.task).map_err(|error| error.message)?);
    Ok(())
}

pub fn restore(restore: Restore) -> std::result::Result<(), String> {
    println!("{}", put_back(restore).map_err(|error| error.message)?);
    Ok(())
}

pub fn run(admin: Admin) -> std::result::Result<(), String> {
    println!("{}", answer(admin.task).map_err(|error| error.message)?);
    Ok(())
}
