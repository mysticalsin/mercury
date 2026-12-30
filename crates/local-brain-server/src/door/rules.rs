//! One line per path that exists on a server. What is not here answers 404.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Anyone,
    /// Everybody who is signed in. The inner app checks what they may see and change, as on a Mac.
    Member,
    /// The owner of the server.
    Owner,
    /// It needs the person's own computer, or it has no place on a server.
    Never,
}

#[derive(Debug)]
pub struct Rule {
    /// Exactly as a router writes it.
    pub path: &'static str,
    /// GET and HEAD.
    pub read: Who,
    /// Everything else.
    pub write: Who,
    /// A write needs a sign-in that is less than ten minutes old.
    pub fresh: bool,
    /// So does a read: a download that carries a person's things away.
    pub fresh_read: bool,
}

/// Asked and changed by everybody who is signed in.
const fn member(path: &'static str) -> Rule {
    Rule { path, read: Who::Member, write: Who::Member, fresh: false, fresh_read: false }
}

/// Only read, by everybody who is signed in. The router has nothing else there.
const fn shown(path: &'static str) -> Rule {
    Rule { path, read: Who::Member, write: Who::Never, fresh: false, fresh_read: false }
}

/// Only changed, by everybody who is signed in.
const fn done(path: &'static str) -> Rule {
    Rule { path, read: Who::Never, write: Who::Member, fresh: false, fresh_read: false }
}

/// Seen by everybody who is signed in, changed by the owner.
const fn set_by_owner(path: &'static str) -> Rule {
    Rule { path, read: Who::Member, write: Who::Owner, fresh: false, fresh_read: false }
}

/// The owner's alone.
const fn owner(path: &'static str) -> Rule {
    Rule { path, read: Who::Owner, write: Who::Owner, fresh: false, fresh_read: false }
}

/// Only changed, by the owner.
const fn owner_does(path: &'static str) -> Rule {
    Rule { path, read: Who::Never, write: Who::Owner, fresh: false, fresh_read: false }
}

/// Read by anybody at all, without a sign-in. The door answers it itself and says nothing about
/// what exists.
const fn anyone_reads(path: &'static str) -> Rule {
    Rule { path, read: Who::Anyone, write: Who::Never, fresh: false, fresh_read: false }
}

/// Sent to by anybody at all, without a sign-in. The door checks a signature itself.
const fn anyone_sends(path: &'static str) -> Rule {
    Rule { path, read: Who::Never, write: Who::Anyone, fresh: false, fresh_read: false }
}

const fn never(path: &'static str) -> Rule {
    Rule { path, read: Who::Never, write: Who::Never, fresh: false, fresh_read: false }
}

impl Rule {
    const fn fresh(self) -> Self {
        Rule { fresh: true, ..self }
    }

    const fn fresh_read(self) -> Self {
        Rule { fresh_read: true, ..self }
    }
}

pub const RULES: &[Rule] = &[
    // The session and the account. Signing out and the list of devices are the door's own calls:
    // the two routes here are about windows on one computer.
    shown("/api/session"),
    never("/api/account/sessions"),
    never("/api/account/sign-out"),
    member("/api/account/removal").fresh(),
    // The two addresses that strangers may ask, both off until an admin allows them: a signed
    // message that starts a schedule, and one published page. Their own limits are in public.rs.
    anyone_sends("/api/hooks/{id}"),
    anyone_reads("/p/{token}"),
    // Workspaces. Who may do what inside one is checked by the workspace itself. Making one is the
    // owner's: a restore is only for somebody who owns every workspace here.
    owner_does("/api/workspaces"),
    done("/api/invitations/{wid}"),
    shown("/api/w/{wid}"),
    shown("/api/w/{wid}/delta"),
    shown("/api/w/{wid}/revision"),
    done("/api/w/{wid}/context/pack"),
    done("/api/w/{wid}/context/reflect"),
    done("/api/w/{wid}/confirmations"),
    done("/api/w/{wid}/action/{op}"),
    done("/api/w/{wid}/action/brain.retry-file"),
    shown("/api/w/{wid}/item/{key}"),
    shown("/api/w/{wid}/org"),
    shown("/api/w/{wid}/factory"),
    shown("/api/w/{wid}/storage"),
    done("/api/w/{wid}/outside"),
    done("/api/w/{wid}/outside-look"),
    done("/api/w/{wid}/outside/{key}"),
    // Taking one's own data away. The downloads need a fresh sign-in too, so that an old session
    // can't carry everything off.
    member("/api/exports").fresh(),
    shown("/api/exports/{key}").fresh_read(),
    shown("/api/w/{wid}/export").fresh_read(),
    shown("/api/export/noura").fresh_read(),
    done("/api/exports/{key}/remove"),
    // What agents may not read, and who read what. Each person's own, in their own folder.
    shown("/api/notes/{id}/readers"),
    done("/api/notes/{id}/closed"),
    shown("/api/items/{id}/readers"),
    member("/api/folders/closed"),
    // Files, pages of the web and drafts, all inside a workspace and checked by it. Addresses
    // inside a network are refused below, by the floor.
    done("/api/w/{wid}/library-search"),
    shown("/api/w/{wid}/history/{key}"),
    done("/api/w/{wid}/upload"),
    shown("/api/w/{wid}/files/{key}"),
    shown("/api/w/{wid}/preview/{key}"),
    shown("/api/w/{wid}/schedules/{key}/gaps/{gap}"),
    shown("/api/w/{wid}/schedules.ics"),
    done("/api/w/{wid}/read-page"),
    done("/api/w/{wid}/webpage"),
    done("/api/w/{wid}/refresh-page"),
    done("/api/w/{wid}/audit"),
    done("/api/w/{wid}/company/read"),
    done("/api/w/{wid}/draft-agent"),
    done("/api/w/{wid}/skill-draft"),
    shown("/api/w/{wid}/brain-client"),
    shown("/api/events"),
    // The person's own record.
    shown("/api/actions"),
    shown("/api/actions/export"),
    done("/api/actions/verify"),
    done("/api/actions/keep"),
    done("/api/actions/confirm"),
    // Models and their keys belong to the whole server. Members see which models there are.
    // Looking for programs, and using one, starts it on this machine.
    shown("/api/models"),
    shown("/api/models/limits"),
    owner("/api/model-setup"),
    never("/api/model-setup/programs"),
    never("/api/model-setup/program"),
    owner_does("/api/model-setup/key").fresh(),
    owner_does("/api/model-setup/test"),
    owner_does("/api/model-setup/remove").fresh(),
    owner("/api/connect/llm").fresh(),
    // What everybody may use, and the switch that stops all agents.
    owner("/api/limits"),
    // Privacy and what was set for Mercury as a whole.
    set_by_owner("/api/privacy"),
    shown("/api/policy"),
    // The copies of the database beside it are for Mercury on a person's own computer. Putting one
    // back would bring back every password, key and session of its day. A server has its own backups.
    never("/api/backups"),
    never("/api/backups/restore"),
    never("/api/backups/cancel"),
    // A full copy goes into a folder of the person's own computer.
    // A Mac's connections to companies: the keys lie in that person's own Keychain.
    never("/api/company"),
    never("/api/company/connect"),
    never("/api/company/{id}/open"),
    never("/api/company/{id}/disconnect"),
    never("/api/company/preview"),
    never("/api/company/sent"),
    never("/api/company/{id}/places"),
    never("/api/company/{id}/send"),
    never("/api/company/{id}/take-back"),
    never("/api/company/moved"),
    never("/api/company/moved/{workspace}/back"),
    never("/api/company/{id}/move/{workspace}"),
    // What a person's Mac sends here: one item into a workspace of theirs, or a workspace that moves.
    // Making a workspace is the owner's, so moving one in is too.
    done("/api/w/{wid}/sent/upload"),
    owner_does("/api/moves/upload"),
    // The copy of a company's backups that a Mac keeps in a folder of its own.
    never("/api/company/{id}/copy"),
    never("/api/company/{id}/copy/now"),
    never("/api/company/{id}/copy/off"),
    never("/api/company/{id}/step"),
    never("/api/company/{id}/step/keep"),
    never("/api/company/{id}/step/answer"),
    never("/api/company/{id}/step/now"),
    never("/api/company/{id}/step/send"),
    never("/api/keep"),
    never("/api/keep/list"),
    never("/api/keep/on"),
    never("/api/keep/off"),
    never("/api/keep/now"),
    never("/api/keep/everything"),
    never("/api/keep/bring"),
    // A Mac keeping folders of the person's own notes in step with the ones here.
    shown("/api/step/folders"),
    shown("/api/step/list"),
    member("/api/step/file"),
    done("/api/step/trash"),
    done("/api/step/rename"),
    done("/api/step/locked"),
    done("/api/step/folder"),
    done("/api/step/settle"),
    // Read by calendar apps on the same computer.
    never("/calendar/{file}"),
    // Connected apps. A connection is the person's own. A program is run on this machine.
    shown("/api/catalog"),
    shown("/api/apps"),
    member("/api/connections"),
    done("/api/connections/server"),
    never("/api/connections/program"),
    done("/api/sign-ins/{id}/finish"),
    done("/api/sign-ins/{id}/cancel"),
    shown("/api/connections/{id}"),
    done("/api/connections/{id}/reconnect").fresh(),
    done("/api/connections/{id}/check"),
    done("/api/connections/{id}/stop"),
    done("/api/connections/{id}/default"),
    done("/api/connections/{id}/tools"),
    done("/api/connections/{id}/agents"),
    done("/api/connections/{id}/disconnect").fresh(),
    // Accounts of the person at large vendors. How Mercury is registered there is the owner's.
    shown("/api/oauth/providers"),
    owner("/api/oauth/apps").fresh(),
    done("/api/oauth/{provider}/start").fresh(),
    // Where a sign-in comes back to on a Mac. A server has one address for all, /api/oauth/return,
    // which the door answers itself: it takes only what fits the attempt's own cookie.
    never("/api/oauth/{provider}/callback"),
    done("/api/oauth/{provider}/sync"),
    done("/api/oauth/{provider}/retry"),
    shown("/api/copies"),
    shown("/api/copies/{source}"),
    done("/api/copies/{source}/trash"),
    done("/api/oauth/{provider}/disconnect").fresh(),
    done("/api/oauth/{provider}"),
    // Servers with tools, and the company's own server: where words may be sent is the owner's.
    set_by_owner("/api/custom-mcp").fresh(),
    owner_does("/api/custom-mcp/{id}").fresh(),
    owner_does("/api/custom-mcp/{id}/move").fresh(),
    shown("/api/enterprise/status"),
    owner_does("/api/enterprise/connect").fresh(),
    owner_does("/api/enterprise/disconnect").fresh(),
    done("/api/enterprise/push"),
    done("/api/enterprise/batch-push"),
    done("/api/enterprise/pull-skills"),
    shown("/api/enterprise/ontologies"),
    done("/api/enterprise/recall"),
    // Opens a browser on the machine.
    never("/api/enterprise/browser-connect/start"),
    // The person's notes, tasks and meetings. Their own folder, once each person has one.
    shown("/api/overview"),
    shown("/api/search"),
    // Writing style and temporary shares belong to the person's own computer.
    never("/api/style/profile"),
    never("/api/style/adapt"),
    never("/api/share/grants"),
    never("/api/share/grants/{id}"),
    never("/api/share/read"),
    // What another window changed in them, and which of them hold some words.
    shown("/api/changes"),
    shown("/api/matching-notes"),
    set_by_owner("/api/search/model"),
    done("/api/notes"),
    member("/api/notes/{id}"),
    done("/api/notes/{id}/duplicate"),
    shown("/api/notes/{id}/export"),
    shown("/api/notes/{id}/mentions"),
    shown("/api/notes/{id}/related"),
    done("/api/notes/{id}/link-mention"),
    done("/api/notes/{id}/pin"),
    done("/api/notes/{id}/recall"),
    done("/api/notes/{id}/folder"),
    done("/api/notes/{id}/lock"),
    done("/api/notes/{id}/unlock"),
    done("/api/notes/{id}/checklist/toggle"),
    done("/api/notes/{id}/attachments"),
    member("/api/notes/{id}/attachments/{file}"),
    shown("/api/notes/{id}/picture"),
    shown("/api/notes/{id}/versions"),
    shown("/api/notes/{id}/versions/{version}"),
    done("/api/notes/{id}/versions/{version}/restore"),
    done("/api/notes/{id}/template"),
    done("/api/notes/{id}/locked"),
    shown("/api/templates"),
    member("/api/templates/{name}"),
    member("/api/tidy"),
    done("/api/tidy/undo"),
    member("/api/folders"),
    member("/api/smart-folders"),
    done("/api/smart-folders/{id}"),
    done("/api/tasks"),
    done("/api/tasks/{id}"),
    done("/api/tasks/{id}/duplicate"),
    member("/api/meetings"),
    done("/api/meetings/{id}"),
    done("/api/meetings/{id}/actions-to-tasks"),
    done("/api/meetings/words"),
    member("/api/meetings/keep"),
    done("/api/meetings/{id}/lock"),
    done("/api/meetings/{id}/unlock"),
    shown("/api/meetings/{id}/places"),
    done("/api/meetings/{id}/delete"),
    // A recording's sound stays on the computer that made it.
    never("/api/meetings/{id}/sound"),
    shown("/api/meetings/upcoming"),
    done("/api/meetings/brief-words"),
    // A download that carries a meeting away.
    shown("/api/meetings/{id}/export").fresh_read(),
    // A recording is on the computer that made it.
    never("/api/meetings/from-recording/{id}"),
    member("/api/meetings/{id}/minutes"),
    done("/api/meetings/{id}/minutes/accept"),
    done("/api/views"),
    done("/api/views/{id}"),
    member("/api/trash"),
    done("/api/trash/{id}"),
    done("/api/trash/{id}/restore"),
    done("/api/import/noura"),
    // Questions, automations and what Mercury noticed in those notes.
    done("/api/capture/link"),
    done("/api/capture/page"),
    done("/api/capture"),
    shown("/api/import"),
    done("/api/import/preview"),
    done("/api/import/run"),
    done("/api/import/undo"),
    done("/api/firewall/preview"),
    shown("/api/hindsight/graph"),
    done("/api/hindsight/reflect"),
    member("/api/hindsight/labels"),
    done("/api/context/pack"),
    done("/api/context/reflect"),
    shown("/api/alerts"),
    done("/api/alerts/{id}/dismiss"),
    done("/api/alerts/{id}/snooze"),
    done("/api/alerts/restore"),
    member("/api/alerts/preferences"),
    // Finishing the first steps also says where models may run.
    shown("/api/onboarding"),
    owner_does("/api/onboarding/complete"),
    owner_does("/api/onboarding/reset"),
    member("/api/orbs"),
    done("/api/orbs/{id}"),
    done("/api/orbs/{id}/run"),
    done("/api/genui"),
    shown("/api/agent/threads"),
    done("/api/agent/ask"),
    done("/api/agent/threads/{id}"),
    done("/api/agent/threads/{id}/messages/{message}/drafts/{index}"),
    shown("/api/insights"),
    member("/api/gateway/rules"),
    done("/api/gateway/rules/{id}"),
    shown("/api/gateway/suggestions"),
    // The machine Mercury runs on: its folders, programs and state.
    never("/api/health"),
    never("/api/vault/switch"),
    never("/api/computer"),
    never("/api/w/{wid}/folder-files"),
    never("/api/w/{wid}/local-tools"),
    never("/api/w/{wid}/local-tools/refresh"),
    never("/api/w/{wid}/read-text"),
    never("/api/connectors"),
    never("/api/connectors/{id}"),
    never("/api/connectors/{id}/sync"),
    never("/api/connectors/{id}/disconnect"),
    never("/api/diagnostics"),
    never("/api/diagnostics.zip"),
    never("/api/diagnostics/clear"),
    // Coding chats on its disk.
    never("/api/coding-chats"),
    never("/api/coding-chats/look"),
    never("/api/coding-chats/read"),
    never("/api/coding-chats/stop"),
    never("/api/coding-chats/resume"),
    never("/api/coding-chats/discard"),
    never("/api/w/{wid}/coding-chats/hire"),
    // Parallel git worktrees run local git & dev CLIs on the person's Mac only.
    never("/api/w/{wid}/worktrees"),
    never("/api/w/{wid}/worktrees/{id}"),
    never("/api/w/{wid}/worktrees/{id}/diff"),
    never("/api/w/{wid}/worktrees/{id}/terminal"),
    never("/api/w/{wid}/worktrees/{id}/run"),
    never("/api/w/{wid}/worktrees/{id}/stop"),
    never("/api/w/{wid}/worktrees/{id}/revert"),
    never("/api/w/{wid}/worktrees/{id}/commit"),
    // The switch for the computer's own prompt has no place here: a server asks for the password at
    // its door. The check changes nothing. A window asks it before a download, so that the question
    // for the password comes first.
    never("/api/identity"),
    done("/api/identity/check").fresh(),
    // Other programs on the computer that use Mercury, with keys made for this machine.
    never("/api/connect/status"),
    never("/api/connect/install"),
    never("/api/connect/uninstall"),
    member("/api/connect/clients").fresh(),
    member("/api/connect/clients/{id}").fresh(),
    shown("/api/connect/tools"),
    // Each person's own choice of what their keys may do, asked for as a new key is.
    member("/api/connect/adding-only").fresh(),
    // A key for another AI tool stands for the person. The door looks up whose it is.
    anyone_sends("/mcp"),
    // Its screen, its pointer and its windows.
    never("/api/hover"),
    never("/api/hover/start"),
    never("/api/hover/off"),
    never("/api/hover/stop"),
    never("/api/hover/resume"),
    never("/api/hover/ask"),
    never("/api/hover/approve"),
    never("/api/hover/deny"),
    never("/api/hover/settings"),
    never("/api/hover/permissions"),
    never("/api/hover/history"),
    never("/api/hover/history/clear"),
    // Its microphone and its voice.
    never("/api/talk"),
    never("/api/talk/start"),
    never("/api/talk/send"),
    never("/api/talk/mute"),
    never("/api/talk/quiet"),
    never("/api/talk/held"),
    never("/api/talk/cancel"),
    never("/api/talk/end"),
    never("/api/talk/sample"),
    never("/api/talk/read"),
    // Help during a call reads what this computer is recording.
    never("/api/call/ask"),
    never("/api/call/check"),
    never("/api/call/said"),
    never("/api/call/hint"),
    never("/api/voice/models"),
    never("/api/voice/models/{id}"),
    never("/api/voice/models/{id}/download"),
    never("/api/voice/transcribe"),
    never("/api/voice/recorder"),
    never("/api/voice/recorder/{action}"),
    never("/api/voice/dictation"),
    never("/api/voice/dictation/{id}"),
    never("/api/voice/dictation/{id}/audio"),
    never("/api/voice/dictation/{id}/stop"),
    never("/api/voice/meetings"),
    never("/api/voice/meetings/{id}"),
    never("/api/voice/meetings/{id}/transcript"),
    never("/api/voice/meetings/{id}/audio"),
    never("/api/voice/meetings/{id}/pause"),
    never("/api/voice/meetings/{id}/resume"),
    never("/api/voice/meetings/{id}/stop"),
    never("/api/voice/meetings/{id}/recover"),
    never("/api/voice/meetings/{id}/details"),
    never("/api/voice/meetings/{id}/gap"),
    never("/api/voice/words"),
    // Enterprise Multi-Tenant Control Plane, Governance, WORM Audit, Legal Holds & DEK Rotation.
    shown("/api/enterprise/posture"),
    owner("/api/enterprise/tenants"),
    owner("/api/enterprise/tenants/{tid}"),
    owner("/api/enterprise/tenants/{tid}/config").fresh(),
    owner("/api/enterprise/tenants/{tid}/quotas").fresh(),
    owner("/api/enterprise/tenants/{tid}/members").fresh(),
    owner("/api/enterprise/tenants/{tid}/tokens").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/tokens/{id}").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/workspaces"),
    owner_does("/api/enterprise/tenants/{tid}/suspend").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/offboard").fresh(),
    owner("/api/enterprise/tenants/{tid}/legal-holds"),
    owner_does("/api/enterprise/tenants/{tid}/legal-holds/{id}/release").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/backup").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/restore").fresh(),
    owner_does("/api/enterprise/tenants/{tid}/rotate-key").fresh(),
    owner("/api/enterprise/tenants/{tid}/usage"),
    owner("/api/enterprise/audit"),
    owner("/api/enterprise/audit/verify"),
    owner("/api/enterprise/audit/export").fresh_read(),
    // Operational Kubernetes / Prometheus telemetry endpoints (probes handled outside the door).
    never("/healthz"),
    never("/readyz"),
    never("/metrics"),
    // The page about a damaged workspace, and every address that nothing answers.
    never("/api/recovery"),
    never("/recovery.js"),
    never("/api/{*rest}"),
];

/// Operations under `/api/w/{wid}/action/{op}` that need a fresh sign-in.
pub const FRESH_ACTIONS: &[&str] = &[
    "people.invite",
    "people.role",
    "people.remove",
    "workspace.delete",
    // What opens something to people without an account.
    "links.allow",
    "hook.make",
    "page.publish",
];

pub fn find(path: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.path == path)
}
