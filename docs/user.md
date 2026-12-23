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
- **Something broke:** press the bug button. "Save diagnostics" makes a zip on your Mac to give to IT. Nothing is
  sent by itself.

## Bringing your agents, skills and habits

- **Import an agent** (Marketplace): a file, a folder or a ZIP. The review lists what comes along and what does not,
  with what to do instead. The folder or ZIP of a personal assistant (with a `SOUL.md`, `IDENTITY.md` or `persona.md`
  at its top or in `workspace`, and no agent definitions of its own) becomes one
  agent with its notes as private pages and its skills. Long texts are split into numbered pages; a skill that
  is too long keeps its first part and says so. `.tar.gz` backups
  are not opened: unpack them first. After hiring, Mercury asks about each app the agent used. Nothing is allowed
  until you press Allow.
- **Chats of coding assistants:** in Marketplace, "From your chats", "Look on this Mac". Mercury counts the Claude
  Code and Codex chats by file name, size and date, then asks. After your yes it reads your own messages of the last
  90 days (at most 400 chats and 200 MB), on this Mac, and suggests up to five agents. You can stop and resume.
- **Share a copy** (an agent's "How it works"): instructions, skills, tools and apps it works with, schedules and your
  name. A list shows names, addresses, numbers and links that look private. A key, a password or
  a sign-in line blocks the copy.
- **Skills:** each says when to use it and which tools it needs. Describe one in a sentence and your chosen model
  drafts it for you to check, or bring in several `SKILL.md` files or a folder, one review each (the first 25 at a time). An agent may open one
  of its own switched-on skills when it fits; the reply says "Used skill".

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

## Your data

Notes are plain files in your Mercury folder. You can open them in Finder or Obsidian. What is stored, what is
encrypted and how to delete it: [security.md](security.md).
