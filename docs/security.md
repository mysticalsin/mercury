# Security

For IT and security teams. Outside addresses are in [outbound.md](outbound.md).

## Two rules to set first

1. **Require FileVault.** Mercury does not encrypt your notes, chats or files. Disk encryption is what protects them
   on a lost or stolen Mac.
2. **One person per Mac**, or at least one macOS account per person. Mercury has no password of its own. Whoever uses
   the macOS account, and any program running under it, can read its files.

## What may leave the Mac

On-device only is on for a new installation. While it is on, agents and schedules send nothing to
another computer, and Mercury asks before each web page, download or company server that a person asks for. An
organization can hold it on and limit providers, models, apps, folders and features ([admin.md](admin.md)). What it
covers exactly is in [outbound.md](outbound.md).

Switching it off is remembered in two places: the notes folder, and Mercury's own state folder on this Mac, for that
folder's real path and vault id. Both have to say that cloud models are allowed. A shared or synced folder that says
so cannot switch it off by itself: Mercury keeps it on and asks once. Only the settings screen, that question and the
end of setup write the yes on this Mac.

## What is stored where

Everything is on the Mac, unless a person connects something ([outbound.md](outbound.md)).

| Place | What |
|---|---|
| `~/Mercury`, or the folder the person chose | Notes, meetings, tasks, attachments and templates as plain files. In `.rain/`: settings, older versions, trash |
| `~/Library/Application Support/dev.rain.mercury` | `workspace.sqlite` (agents, chats, uploaded files, pages, settings), its backups, meeting recordings, speech and search models, Hover's history, app connections, logs |
| macOS Keychain, items named `dev.rain.mercury` | Model keys, account and department tokens. Where an app connection cannot use the Keychain, its secret is encrypted with a key kept on this Mac |
| Folders macOS keeps for the app | Window data and the cookies of agent browser windows |

If the notes folder is in iCloud Drive, OneDrive or another synced folder, that service gets a copy of it.

## Chats of coding assistants

Mercury looks into `~/.claude/projects` and `~/.codex/sessions` only when a person asks it to. It first reads names,
sizes and dates. Files are opened only after a yes, which is written into the record of actions. Only the person's own
messages are used. Code, paths, addresses and what looks like a secret are dropped as they are read; this is a filter,
not a guarantee. What is read stays in memory, is grouped by words or by a model that runs on this Mac, and is never
sent to another computer. Only the job descriptions the person keeps are stored. An organization's list of allowed
folders applies.

## The Brain

- Permissions are applied before anything is ranked. The index used to search by meaning is built on this Mac.
- A picture is sent to a model on another computer only after the person allows it, never while On-device only is on, and a row is
  recorded before it leaves. The yes covers only pictures added by hand afterwards, never those already waiting or copied from a connected folder.
- A forgotten contact leaves a salted SHA-256 fingerprint so an automatic source does not add them again. It is not
  the name or address, but someone who has the database and guesses an address can check the guess.
- A deleted shared entry, with its text, stays in the database for 30 days so that it can be restored.

## Encrypted and not encrypted

- **Encrypted:** keys and tokens (Keychain), and notes a person locks.
- **Not encrypted by Mercury:** everything else, including the database, its backups, recordings, exports kept for
  download and logs.

## Locked notes and their limits

A person locks a note with a passphrase of 12 characters or more. The text and attachments are encrypted with
AES-256-GCM, the key derived with PBKDF2-SHA256 in 600,000 rounds. There is no recovery without the passphrase.

- The folder, department, category, author, dates and pin stay readable.
- Older backups, copies made elsewhere (sync services, Finder copies) and text already copied into other files can
  still hold what was readable. Mercury names the files it finds and changes none of them.
- Locked text is left out of search and is not given to agents or outside AI apps.
- Before something is sent to a company server, the titles of locked notes are replaced, and a file that goes whole
  and holds one is refused. This is a check of names: it does not find a locked note's text that you retyped
  elsewhere, and formats that Mercury cannot open are not checked.
- Locking a note is the only lock. Mercury itself does not ask for a password or Touch ID when it opens. Lock the
  screen of the Mac. (Some changes ask for it: see "Proof of identity".)

Details: [FOLDERS.md](rebuild/FOLDERS.md).

## Approvals

What an agent may do depends on its setting. New agents ask first.

| Agent setting | Reading | Writing | High risk (sending, changing files) |
|---|---|---|---|
| Read only | runs | refused | refused |
| Ask me first | runs | asks | asks |
| Just do it | runs | runs | asks |

Work that one agent hands to another, a plan's task and a helper get no more permission than the run they come
from. An "always allow" you gave does not cover handed-over work. A room can only hold an agent to less than its own
setting. A helper can only read.

A task of a plan is not something you said: it cannot start a schedule, open your agent's browser or use what only
your own words in Mercury's chat can. What an earlier task brought back is given to the next one as material to
read, never as part of your request, and takes with it what was read to write it, so locked notes stay hidden.

An outside agent in a room receives only a message the owner typed that starts with its name: no history, files or
tools. Each one waits for the owner's yes on a card with the exact words and address, is written into the record of
actions before it leaves, and is refused with On-device only. Its answer is screened like any text from elsewhere.

Shared rooms and shared agents never exceed "Ask me first". An approval runs exactly what was shown. Approved
file changes and app sends wait 5 seconds with Undo. Text from websites, messages, files and tools is
checked for instructions before a model sees it. That check can miss things, so read what you approve.

Words a colleague wrote that no admin accepted for the whole workspace (an item or file shared with a team, a
room note) are given to the model with the writer's name. A run that holds them asks before every change, also
with "Just do it", and so do the turns that follow from it. In a shared room every change asks already, and the
model is told who wrote which message. A colleague's agent says on its page and above the message box when its
instructions changed since you last used it.

What a person shared with a team ends when they are removed or switched off: nobody finds it, and running work
that used it stops. It is back when they come back. Nothing runs under the account of somebody who is removed
or switched off, also not from a card on a room's board.

In a connected app or an own server, each agent also has a level for that connection: Read, Create and change,
Send, or Everything, with or without a yes for every change. It is checked when tools are offered and again when
one is called. It only narrows the table above. Sending, deleting and paying always ask. A key or OAuth client ID for an
own server is kept in the Keychain. A change of level or of default account is written to the record of actions.
An own server's "read only" mark is not believed: such a tool needs Create and change at least, so there is no
Read level there. Mercury's own request tools for a directory app stay reviewed when an update only rewords them
with the same risk and input.

## Things in connected apps that need you

Off for every account until you switch it on. While it is on, Mercury sends only read requests to that account: the
headers and first lines of recent mail, mentions and direct messages, unanswered invitations, assigned issues and
requested reviews. The requests follow your organization's rules and On-device only, and each look
is a row in the record of actions. Mercury keeps the sender, a title, about 200 characters and a link, never the whole
message. All of it is screened like any other text from outside, and the list your lead agent reads says only what kind
of thing waits. A model sorts only on this computer, unless you allowed a cloud model for that account. The entries
are removed when you switch the account off or disconnect it.

## Sending a mail card

A mail an agent writes with `write_email` sends nothing by itself. It is sent only by the person's press on its card,
from their own Gmail or Outlook connection, with the recipients, subject and text shown there. No tool, schedule or
agent can press it. An agent can still call a connected mail app's own tools, which ask with their own card.

A card keeps the notes its words were read from, and so does a new version or a retry of it. While one is locked the
card's words are hidden and it cannot be retried, restored or sent. Its request line never holds the subject.

Before anything leaves, a row goes into the record with the service and the account, never the text. Each card
carries one message id of its own. If the answer is lost, or Mercury restarts while sending, it looks for that id in
Sent and never sends again by itself. The text of a mail is not written to a log.

## Proof of identity

The Mac app asks for Touch ID or the Mac's password, if the last proof is older than ten minutes, before: deleting
a workspace or an account, exporting everything (the notes vault too) or downloading an export, changing roles, removing people,
restoring a backup, making or changing a key for another program, and replacing or removing a stored key
(connections, connected accounts, model keys, sign-in apps, the company server). The server holds the rule. The app runs the server in its own process and tells it directly that the prompt succeeded, so no page
or other program can claim it through a request. The owner can switch it off under Settings, Privacy, which needs
the proof itself and is recorded. A Mac without a password, and the server run without the Mac app, keep only the
usual confirmation cards, and Settings says so. This guards an unlocked, unattended screen. It does not guard
against someone who can change the files on the Mac.

## Reading files from outside

A file can be built to stop the program that reads it. PDF, Word, Excel, PowerPoint, OpenDocument, Pages and ZIP
files are therefore read by a second process of Mercury, which opens no window, folder, Keychain or connection of
its own and runs as you. Words go in and out through its input and output. It is ended after 30 seconds, or when it
needs more than 512 MB on a Mac or 256 MB on a server, and at most two run at once. If it cannot be started, the
file counts as not readable. This bounds what a file can use. It is not a sandbox.

Not read this way: pictures and scanned pages, which Apple's own readers look at, the Health app's export and
Mercury's own exports and backups, which are read with limits on their size.

## Files an agent may change

**Agents cannot run commands, scripts or `git` in this version.** No setting turns it on. Mercury has no command tool
of its own for them, but a program you connect runs with your full rights and can do whatever its tools offer,
outside the file rules below.

An agent changes files only after a person ticks "Change files on this Mac" for it, and asks before every change.
The card shows the file, the reason and the lines that go and come. Mercury refuses hidden files, Git data, shell
profiles, editor settings, login items and other files that run by themselves, password stores, its own data, and
files directly in the home folder, in its settings folders or in system folders. It does not write through links.
It also refuses what your shell and Git profiles link to and folders that hold Git data under another name. It cannot
know about your own hook folders or other scripts that something else runs, so read the card.

The old version is kept for "Undo change", readable by your user only. It is removed once it is used, once the change
is older than you keep the record of actions, or with the account. The full rules are in
[CONTRACTS.md](rebuild/CONTRACTS.md).

## Agent browsers

Each agent has a browser window of its own, with cookies and sign-ins that no other agent and no other browser
shares. An agent uses it only when it is private, has "Browser" ticked, works in its owner's own private chat and
on-device only is off.

| An agent | Read only | Ask me first | Just do it |
|---|---|---|---|
| Opens, reads, scrolls, goes back, follows a link | runs | runs | runs |
| Types, chooses, presses any other control | refused | asks | runs |
| Sends a form, or presses what reads as send, buy, pay, delete, publish or confirm (or has no name) | refused | asks | asks |

- The card shows the website, the control's own words, where a form goes and every value in it. A yes holds only
  while the control and the values stay as shown.
- Once a run has read notes, Brain items, files, connected apps or the Mac, opening an address the person did not
  write, and typing, ask at every level that may do them. The same holds after a page of one website was read,
  for an address on another website and for typing there. Later turns of the same chat keep this.
- A button that shows or is called one of those words, or sits in a dialog, asks. Choosing, typing and ticking
  never send a form: the sending is held back.
- While an agent drives, its window loads `https` pages of the workspace's websites only. Before a link is pressed,
  and after a page loads, a name that leads to this Mac or the local network is refused.
- Agents never type passwords, codes, card or bank numbers, and do not see what such a field holds. At a sign-in
  the agent stops and the person signs in themselves, or says to go on without it.
- The record has one row for each step that reaches a website: the website and the step, never typed text.
- Downloads, uploads, camera, microphone and location requests are refused.
- What a page says is screened like any other outside text.

Limits: the words a control shows are the page's own, and a website can run anything when something on it is
pressed or a link is followed. Mercury sees the main document only, not frames from other sites or closed
components. A page that sends a form later, on a timer, is not held back. A redirect or script can contact a
public name that leads inside the local network before the page is closed unread. The browser data of an agent stays until "Clear browser data" or "Sign out".

## Hover

Hover controls other apps. It is off until the person turns it on, asks before every click and keystroke, and
refuses password managers, private browser windows and banking pages it knows. No such list is complete.

An agent can use the same from a chat only when it is the person's own private agent, in their private chat, with
"Use other apps on this Mac" ticked and Hover on. Every step goes through the same rules and record as above after
its own yes. Emptying the trash, erasing, quitting apps, closing windows or tabs from a menu, pasting, the Apple menu,
password fields and card or bank numbers, security settings and login windows are refused whatever was said yes to. The words of the window go to the
agent's model, after the check for instructions hidden in text. See [HOVER.md](rebuild/HOVER.md).

## The app itself

- The interface talks to a server inside the app on `127.0.0.1` only. Each start makes a new token, and every
  request needs it.
- Releases are signed with a Developer ID, notarized by Apple and built with the hardened runtime. Each release has
  `SHA256SUMS.txt` and a CycloneDX component list.
- It does **not** run in the Apple App Sandbox: it works with folders and apps the person chooses.
- There is no automatic update. Someone has to install new versions.

| Entitlement | Why |
|---|---|
| `com.apple.security.device.audio-input` | Microphone, for dictation, talking and meeting recordings |
| `com.apple.security.automation.apple-events` | Hover changes a setting such as dark mode through System Events, after a yes |

macOS permissions, all optional and asked by macOS: Microphone, Speech Recognition (talking), Screen Recording (sound of other apps in a meeting,
and Hover), Accessibility (Hover and pointing at elements), Full Disk Access (reading Notes, Messages and Reminders
once connected). Web views may load plain `http` pages so that agent browser windows can open them.

Another AI app on the Mac can use Mercury if the person gives it a key (MCP). Treat that app as having whatever the
key covers, and whatever that app sends to its own service is outside Mercury's control.

- The address is `/mcp` on 127.0.0.1, with the key, the Host check and the Origin check. Keys are stored as hashes.
- A key is Read only unless the person chose more. It is not shown tools above its access. It never reaches locked
  notes, settings or secrets, and in the company Brain only what the whole workspace shares.
- A key works only while its person is a member of that workspace. Removing it counts from the next request.
- Every call, and every key added, changed or removed, gets a row in the record before it happens. The key list keeps
  kinds and counts of what was read for 7 days, never text.
- Text a tool sends is marked with the key's name. A Brain note that gives orders to assistants waits for review, and
  one that holds a key or password is refused.
- At most 10 keys, and 120 requests a minute for each.

## Talking

Speech is turned into text by Apple's Speech framework with on-device recognition required. A language without an
on-device model is refused; there is no server fallback and nothing is downloaded. Replies are read by the voices
installed on the Mac. Sound is never written to disk or sent. The words are kept only as the chat message. Words
that were not sent stay in memory for at most ten minutes. Nothing said can approve a card. An organization that
switches off dictation switches off talking as well, also during a conversation.

## Logs and diagnostics

`logs/` in the application support folder keeps 7 days, at most 512 KB a day. A line says when, how serious and
where in the source code. It does not hold the words of a message, so no note text, keys or addresses. A crash is
recorded as version and place. "Report a problem", then "Save diagnostics", lists the files and saves them as a zip.
A problem report is one file the person saves and sends: the text, their screenshots, and the technical details
they left ticked (versions, the last error lines from these logs, failed runs without their text, and the steps of
the open chat only if ticked). Nothing is sent.

## Backups

Mercury copies its database when it starts, at most once a day, and before an update or a restore, and keeps 5 of
each kind beside it. Restore under Settings, Privacy. A restore puts back every workspace in the database, so only a
person who owns all of them can start or cancel one. These are on the same disk. Use Time Machine or your own backup
for the two folders above. Keychain items are not in a copy of those folders.

## Deletion

- A note: delete it, then "Delete for good" in the trash.
- A person removed from a workspace: access ends at once, shared things move to the owner or a chosen admin, and
  what was private to them is deleted after 30 days. Older database backups can still hold it.
- The account: Settings, Privacy, "Delete account". It removes the profile, private chats, files and agents from the
  database and its backups, erases Hover's data, forgets the folders and tool addresses chosen for agents and disconnects the apps under Settings, Connections. It does **not**
  remove the notes folder, downloaded copies, recordings, logs, account sign-ins made under Mercury mind, Connections
  (disconnect those there first) or anything at an outside service. On a server it does remove the person's notes
  folder there; backups of the server made before still hold it.
- Everything: turn off "open at login", quit Mercury, then delete the app, the notes folder,
  `~/Library/Application Support/dev.rain.mercury`, the folders named `dev.rain.mercury` under `~/Library/WebKit` and
  `~/Library/Caches`, and the Keychain items named `dev.rain.mercury`. Remove Mercury's access at each connected
  vendor.
