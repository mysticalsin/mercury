//! `local-brain admin`: what whoever runs a server does on its console. It works on the data folder,
//! also while the server runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Subcommand};
use crew_core::sign_in::{Accounts, link_address, server_address};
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
                    let state: String = match (p.disabled, p.joined) {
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

pub fn run(admin: Admin) -> std::result::Result<(), String> {
    println!("{}", answer(admin.task).map_err(|error| error.message)?);
    Ok(())
}
