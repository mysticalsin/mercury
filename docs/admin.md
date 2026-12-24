# Managing Mercury

Deliver `mercury-policy.mobileconfig` (edited) with your device management, as a device profile.
macOS then writes `/Library/Managed Preferences/dev.rain.mercury.plist`. Mercury reads that file only,
and only when root owns it and nobody else can write it. It reads it again before each use, so a
change applies without a restart.

- No file: Mercury behaves as usual.
- A key left out: that rule does not apply.
- A file that cannot be read, has a wrong value type or has the wrong owner: the strictest setting
  (everything below off), with a message that says so.
- A misspelled key is ignored. Check the spelling.

| Key | Type | Effect |
| --- | --- | --- |
| `onDeviceOnly` | boolean | `true` holds "Only use models on this computer" on. Nothing is sent to another computer, also not by hand: no web reads, downloads, online apps or company server. |
| `allowedProviders` | list | Model providers: `ollama`, `lm-studio`, `anthropic`, `openai`, `gemini`, `openrouter`, `xai`, `groq`, `deepseek`, `mistral`, `custom`, `claude-code`, `codex`, `gemini-cli`, `opencode`. A listed provider works only at its usual address, `ollama` and `lm-studio` only on this Mac and without cloud models, unless `custom` is listed too. |
| `allowedModels` | list | Exact model names, such as `qwen3:0.6b`. |
| `allowedApps` | list | Apps by the name shown in the app directory or under accounts. |
| `allowCustomServers` | boolean | `false` stops people's own tool servers and outside agents. |
| `allowPrograms` | boolean | `false` stops connected programs (MCP programs). |
| `allowHover` | boolean | `false` switches Hover (screen control) off. |
| `allowDictation` | boolean | `false` stops dictation, talking, transcription and meeting recording. |
| `allowCommands` | boolean | No effect in this version: agents cannot run commands, whatever this says. Kept so a policy stays valid. |
| `allowedFolders` | list | Full paths. Agents change files and read connected folders only inside them, and in their own folder. |
| `enterpriseServer` | text | The one company server people can sign in to, starting with `https://`. |

When the organisation does not hold it, the person's own setting counts as off only with their yes on that Mac. A
notes folder handed out or synced with "cloud allowed" in it does not switch it off.

## People

- **Invite** under Settings, Workspace, on a Mercury that runs on a server. An invitation is valid for seven days; the list shows until when, and
  "Renew" starts seven new days. It can only be accepted by the address it names, and it is worth what its sender
  may do when it is accepted: an admin's brings in a member, and once the sender is a member or gone it is void.
- **Sign-in links** (the owner of the server makes them) join only the workspaces whose invitations were open when
  the link was made. For somebody who already has a password, a link only sets a new one, and they answer their
  invitations in the app, so inviting them makes no link.
- **Remove** a person from the same list. A card first shows what they share (rooms they own, shared agents, pages,
  schedules, files) and asks who takes it over: the owner or an admin. Their access and running work end at once,
  rooms keep working, and their schedules arrive paused. What they added to another person's room stays with
  that room's owner. Earlier versions from before something was shared are deleted; for things made before this
  version of Mercury, all earlier versions are. What was private to them stays closed for 30 days, so that
  inviting them again in that time brings it back once they accept, and is then deleted. Nobody else can read it
  in between. Database backups made before that day can still hold it.
- Somebody who is in no workspace keeps their sign-in, their own notes and the export of their data. No model is
  asked for them until they are invited again.
- **Teams** show the first names of their members. Adding or taking out a person saves at once, with Undo.
- **Proof of identity:** see [security.md](security.md). No policy key controls it.

## What "on-device only" does not cover

- A local proxy or a local model server on the same Mac that itself sends data on is outside Mercury's control.
- Links a person opens go to their own browser.
- A folder that another program syncs (iCloud, OneDrive) is synced by that program.
