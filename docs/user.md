# Using Mercury

Mercury is a workspace of AI agents on your Mac. They work with your notes, files, meetings and apps, and ask before
they change anything.

## Before you start

- A Mac with macOS 14 or later, with FileVault on.
- Your own macOS account. Mercury has no password of its own.

## The first hour

1. Get the Mercury `.dmg` for your Mac (Apple silicon or Intel) from your IT team or the release page. Drag Mercury
   into Applications and open it.
2. Setup opens. Every step can be skipped, and you can run it again from Settings, Mercury.
   - **How agents think.** "Local tools" is chosen at first. It is not an AI model: it searches your notes, fills in
     drafts and saves files with commands that start with `/`. For a model on your Mac, install Ollama or LM Studio,
     add a model there and press "Check again". For a model with your own key, finish setup, then add the key under
     Mercury mind, Connections, Models and turn off "Only use models on this computer".
   - **This computer.** Where your notes are.
   - **Your workspace** (administrators). Your company website, if you want.
   - **Apps.** Which apps you use. This only suggests agents. Nothing is connected.
   - **Mac permissions.** All optional. macOS asks only when you press a button.
   - **Your work** and **your first agents.** Pick up to five.
   - **Your first task.** It waits in the chat until you press Send.
3. Add a file with the + in the chat and ask about it.

## Everyday use

- **Agents:** chat with Mercury and your other agents. Press ⌘N to hire another and ⌘K to search.
- **Canvas:** what is running and what waits for your answer.
- **Brain:** what agents may know. **Artifacts:** what they made. **Marketplace:** more agents.
- **Mercury mind:** your notes, meetings, tasks, mind graph, automations and connections.
- **Approvals:** when an agent wants to change or send something, read the card. It shows exactly what will
  happen. Say no if you are unsure. File changes and sends wait 5 seconds with Undo. Agents do not run commands.
- **Something broke, or you have an idea:** press the bug button. Choose what it is, write, and add screenshots by
  paste, drop or file. Technical details are listed first and each can be left out. You get one file to save and
  send yourself: Mercury sends nothing. "Save diagnostics" makes a zip of the log files for IT.

## Off until you turn it on

| What | Where to turn it on |
|---|---|
| Cloud AI models | Mercury mind, Connections, Models |
| Connected apps, such as mail or a CRM | Settings, Connections, then allow each agent |
| The department server | Mercury mind, Enterprise |
| Hover, which clicks and types in other apps | Settings, Hover |
| Changing files on this Mac, with your approval each time | Tick "Change files on this Mac" for that agent |
| Speech models for dictation and meetings | Downloaded only after you agree |
| Notch and notification banners | Settings, Notch and Notifications |
| Opening Mercury at login | Settings, Devices |

The agent dock at the edge of the screen is on from the start. Turn it off under Settings, Agent dock.

## Working with others

- **Invitations** are open for seven days. Join, decline, or choose "Not now" to be asked again at the next start.
  An invitation shows only when you are signed in with the address it was sent to.
- **Touch ID:** before deleting a workspace or your account, exporting everything, changing roles, removing people,
  and replacing or removing a stored key, the Mac app asks for Touch ID or your Mac's password if you last passed
  more than ten minutes ago. The owner can switch this off under Settings, Privacy.

## Your data

"Export everything" (Settings, Privacy) makes one zip. Its README explains every part. A file that is too large or
cannot be read is left out and named in `left-out.md`.

Notes are plain files in your Mercury folder. You can open them in Finder or Obsidian. What is stored, what is
encrypted and how to delete it: [security.md](security.md).
