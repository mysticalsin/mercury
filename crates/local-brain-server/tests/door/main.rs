//! The door of a server over real loopback connections. All identities are synthetic.

mod case;
mod apps;
mod backup;
#[path = "../../../app-directory/tests/common/mod.rs"]
mod vendor;

mod checks;
mod company;
mod copies;
mod free_port;
mod headroom;
mod hostile_server;
mod in_step;
mod isolation;
mod keys;
mod keys_after;
mod load;
mod notes;
mod program;
mod public;
mod quiet;
mod sessions;
mod settings;
mod sizes;
mod teams;
mod to_company;
mod two_people;
mod waits;
