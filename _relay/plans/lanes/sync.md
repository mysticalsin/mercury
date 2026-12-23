# Lane sync

Branch `tony/fix2-sync`, worktree `target/swarm/folders`.

YOUR LIST
F11 to F19, F21, F22 and F29.
Files: crates/workspace-core/src/{alerts.rs,insights.rs,graph.rs,connectors.rs,vault/notes.rs,vault.rs}, crates/local-brain-server/src/vault_routes.rs, apps/desktop/src/mercury/{recorder.ts,smart.ts}.
Decisions: a due phrase that is not a date ("by friday") is kept as the task's text and resolved to a date only when it is certain; it never stops the rest. A task remembers the note it came from by the note's id and the action's own text or number, so finishing the task ticks the action, and renaming the note or editing the task makes no double (read older tasks that only have a title too). A copy of an outside item that the person deleted stays deleted: remember the item's own id in the sync progress file. Two notes with one title: a link goes to the note named by id where there is one, and otherwise the same rule everywhere (the note in the same folder first, then the oldest), written once and used by every screen. A note without an id gets one the first time Mercury writes or moves it; reading alone writes nothing. "Today" uses the time zone chosen in the workspace settings if there is one, otherwise the Mac's: find how the other half stores it and pass it in, without a new dependency from workspace-core to crew-core.
