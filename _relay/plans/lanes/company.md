# Lane company

Branch `tony/x-company`, worktree `target/swarm/rooms`.

LANE: a company with several people. Goal: joining, leaving, exporting and reporting a problem work the way an administrator expects.
Files: crates/crew-core/src/{workspaces.rs,exports.rs,org.rs} and new small modules, apps/desktop/src/shell/{people,settings,export-data,organization}.js, apps/desktop/src-tauri/src/{commands.rs,server.rs} and the server state for the proof of identity, docs/{admin,user,security}.md.
DECISIONS
- An invitation is valid for seven days. The list shows until when, an expired one says so and can be renewed, and an expired one cannot be accepted. The person invited can accept, decline, or choose Not now, which asks again at the next start; someone signed in with another address is told which address the invitation is for only if it is their own second address, otherwise only that it is for a different one.
- Removing a person first shows a card with what they share (rooms they own, shared agents, pages, schedules, files) and who takes it over: the owner, or an admin chosen on the card. Access and running work end at once, shared things move over and rooms keep working, their schedules arrive paused. What was private to them stays closed for 30 days, so that inviting them again brings it back, and is then deleted; the card says exactly that. Nobody else can read it in between.
- Proof of identity in the Mac app: deleting a workspace or an account, exporting everything, changing roles, removing people, and replacing or removing a stored key need Touch ID or the Mac's password if the last proof is older than ten minutes. The rule lives in the server: the Mac shell runs the server in its own process and tells it directly that the proof succeeded (macos-bridge already has the prompt). A page or another program can never claim it through a route. Without the Mac shell (development, tests) or on a Mac without password, the present confirmation stays, and the screen says so. The owner can switch it off in Settings, Privacy, which itself needs the proof.
- Export: a file that is too large or cannot be read is left out and named in a list inside the export, with its size and reason, and the rest completes. A short README explains every part and how to open it.
- Report a problem: choose "Something is broken", "An idea" or "A question", write, and add screenshots by paste, drop or file. Technical details are listed before saving and each can be left out: app and macOS version, the last errors from the existing diagnostics, failed runs without their text; the steps of the open chat only when the person ticks it. The result is one file the person saves and sends themselves: say plainly that Mercury sends nothing. Keep the present redaction of logs.
- Teams show the first names of their members, or that nobody is in them; adding or taking out a person saves at once with Undo.
- Spoken requests have no record of their own in Mercury: leave company-146 out.

## Behaviours

### company-115 (missing, size S)
Behaviour: Invitations lapse two days after they are sent and are then reported as invalid.
Mercury today: Invitations never expire.

### company-118 (partly, size S)
Behaviour: Not now keeps the invitation open and asks again at the next sign-in; a wrong account is told which address to use.
Mercury today: Closing the invitations list keeps it open, but Decline deletes it; no explicit postpone choice, no prompt at next sign-in and no wrong-account guidance.

### company-121 (partly, size M)
Behaviour: Removing a member hands what they shared to the owner or an admin and cuts off their access.
Mercury today: Access ends and their work stops, but nothing is handed over: a shared room they owned loses its members and stops being shared, and their schedules are just switched off.

### company-122 (missing, size S)
Behaviour: Whatever a departing member kept private inside the workspace gets wiped.
Mercury today: Removal stops jobs and membership but does not delete the departed person’s private entries.

### company-132 (partly, size S)
Behaviour: Uploads beyond a size cap are left out and named in a list, so the export still completes; a readme explains the parts.
Mercury today: Over 512 MiB the whole export fails instead of omitting files and listing them.

### company-146 (missing, size S)
Behaviour: The text of spoken requests and their results is deleted automatically after 30 days.
Mercury today: Dictation only types into a chat; there is no separate record of spoken requests and no 30-day expiry.

### company-149 (partly, size S)
Behaviour: A bug button opens a report entry with starting choices for something broken, billing or an idea.
Mercury today: A plain two-field form; no category choices.

### company-153 (missing, size S)
Behaviour: Attach, paste or drop a screenshot onto a report.
Mercury today: No screenshot attachment.

### company-154 (partly, size M)
Behaviour: Technical details are attached automatically: the chat and steps, failed runs, recent errors, app version.
Mercury today: Logs are a separate zip saved by hand; no chat, steps or run history attached.

### company-100 (missing, size S, needs owner decision)
Behaviour: Deleting, exporting, inviting, changing roles or making keys asks for fresh proof if the last sign-in is over 10 minutes old.
Mercury today: No fresh identity check before sensitive changes. The Mac app has a Touch ID or password prompt command (apps/desktop/src/native.ts:181) that no screen calls.

### work-177 (missing, size M)
Behaviour: High-impact actions (removal, data export, invitations, role changes, storing keys) first ask for proof of identity.
Mercury today: A Touch ID command exists but no screen calls it; only ordinary confirmations.

### work-181 (missing, size S)
Behaviour: Invitations expire after seven days.
Mercury today: Invitations never expire.

### agents-120 (partly, size S)
Behaviour: The team list shows each team's member first names, or that no one is in it.
Mercury today: Shows a head count instead of names.

### agents-121 (partly, size S)
Behaviour: Membership changes save immediately, each with an Undo.
Mercury today: Changes apply on Save; no Undo.
