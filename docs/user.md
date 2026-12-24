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
  happen. Say no if you are unsure. File changes and sends wait 5 seconds with Undo. Agents do not run commands. A
  program you connect is different: it runs with your full rights and can do whatever its tools offer.
- **Agent browsers:** open the Browser panel beside an agent with "Browser" ticked. It can open websites and fill
  them in; you see what it is doing, press "Open browser" to watch, and "Take over" to do a step yourself while it
  waits. It asks before it types (under "Ask me first") and always before it sends, buys or deletes. Sign in
  yourself when it asks. Settings, Privacy lists the sites each agent stays signed in to.
- **Something broke, or you have an idea:** press the bug button. Choose what it is, write, and add screenshots by
  paste, drop or file. Technical details are listed first and each can be left out. You get one file to save and
  send yourself: Mercury sends nothing. "Save diagnostics" makes a zip of the log files for IT.

## Talking to Mercury

Press Command-Shift-Space in any app. The small window opens ready to type. Under Settings, Mercury you can make
it start listening instead, or start from "Talk to Mercury" in the menu bar menu. macOS asks for the microphone
and for speech recognition the first time.

- Say what you want and pause, or press the key again while your words show. It becomes a normal message in Mercury's chat, and the
  reply is read to you. Long replies are read at the start only.
- Under the notch you see what is heard and what is said. Mute (Command-Shift-M while a Mercury window has the
  keyboard), Stop talking and End are there. Speaking over Mercury stops its voice.
- "Stop" or "hold on" stops the voice. "Cancel that" stops your newest request. Two requests can run at once.
- Words it is unsure of, or that sound like its own voice, wait as "Not sent" for ten minutes.
- You cannot approve anything by voice. Press the button on the card.
- After four silent minutes the conversation ends. It stays open while a request is still running. If something
  still waits as "Not sent", the microphone is switched off and the words stay until their ten minutes are over
  or you press Send, Dismiss or End.
- Words you had not finished sending when you pressed Mute wait as "Not sent" too.
- Voice, speed, language and the key are under Settings, Mercury. Headphones give the cleanest results.

## Other AI tools

Claude Code, Claude Desktop, Cursor, Codex, Windsurf, VS Code and other programs on this Mac can use what Mercury
knows. Under Mercury mind, Connections, AI apps, press "Add a tool".

1. Choose the program, what the key covers (My notes, Company Brain, or both) and the access. A new key only reads.
2. Copy the key and the steps. The key is shown once. Mercury keeps only a fingerprint of it.
3. The list shows each tool, when it was last used and how much it read in the last 7 days (kinds and counts, never
   text). "Change" and "Remove" count from the next request.

| Access | What the tool can do |
|---|---|
| Read only | Search and read notes, and the shared Brain: search, one item, newest items, people, related items |
| Can add | Also add notes and tasks. With the Company Brain covered: save a private page (up to 2 MB), offer a summary of your conversation, send an agent or a skill for you to review |
| Can change | Also change notes. For an owner or admin: write a Brain note (up to 8 KB) or forget one |

- Pages, summaries, agents and skills live in a workspace, so those tools need a key that covers the Company Brain.
- The switch "Assistants can add notes and tasks but cannot change existing ones" is the upper limit for every key.
- A summary, agent or skill from a tool waits in Needs you. Nothing is kept, hired or switched on until you do it.
- A forgotten Brain note is switched off, not erased. Enable its source in the Brain to bring it back. Uploads and
  synced copies are never changed.
- Claude Desktop, and any tool set up with one click, is connected by starting Mercury's own program. That way it
  only reads the company Brain: it cannot write to it, save a page or a summary, or send an agent or a skill,
  whatever its access. Can add and Can change still count for your notes.
- Web services such as ChatGPT or Claude in a browser cannot reach this Mac, so they cannot be connected.
- At most 10 keys, and 120 requests a minute for each.

## Pages and files

- **New page** (Artifacts, the ⋯ menu) asks what you want: a document, a table, or one of your templates. Any page
  can be saved as a template.
- **Documents.** Click a block to change it. Enter starts the next one, Backspace at the start joins it to the one
  above, and "/" opens a menu of headings, lists, tasks, quotes, code, tables, dividers, pictures from Files and
  links to pages. ⌘B, ⌘I and ⌘K mark words. Drag a block by its handle, or press Alt, Shift and an arrow. The page
  stays Markdown, and "Plain text" shows it whole. Press Save (⌘S). Unsaved words are kept on your Mac until you
  save or discard them, also after you switch workspace or quit. Signing out removes them.
- **Tables.** A cell that starts with "=" calculates: + - * / ( ), comparisons, SUM, AVERAGE, MIN, MAX, COUNT,
  ROUND and IF. Cells can be pasted from Excel or Numbers. A table holds up to 20,000 cells. Export gives a CSV
  file with values, not formulas.
- **From a file.** Open a CSV or Excel file and choose "Make an editable table". An Excel formula comes over as
  the value it last had. Open a text, Markdown, Word or HTML file and choose "Make an editable page". The original
  stays as it was.
- **Any file** up to 100 MB can be kept and downloaded. A kind Mercury does not know is never opened, run or read
  by an agent.
- **Folders** put your pages in your own order. They change nobody's access. Deleting one moves what was inside up.
- **What an agent writes.** When it changes a document on your Mac, press "Keep in Files" on that reply to keep a
  copy.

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

## Connected apps and your own servers

There is one list, under Settings, Connections. Add an app from the directory, a server by its address, or a
program. A server can take its key under a header name you give, or an OAuth client ID (under Advanced). If the
server's team asks for a redirect address to go with that ID, it is `http://127.0.0.1:47219/callback`.
Servers added earlier under Mercury mind, Connections are listed there with "Move to the list"; no agent can use
one until you move it.

- **Which agents, and how far:** open a connection, or "How it works" on an agent, and choose Not allowed, Read,
  Create and change, Send, "Everything, asking before each change" or Everything. Both pages show the same choice.
  In a directory app, reading runs. Changing and sending follow the agent's setting. Deleting and paying always
  ask, and there is no way to switch that off. A tool whose kind nobody can tell counts as Everything.
- **Your own servers and programs** have no Read level. Their word that a tool only reads cannot be checked, so
  such a tool counts as a change and asks unless the agent is set to Just do it.
- **What you chose when hiring** (no access, read only, ask first) is where the choice starts when you first
  allow that agent. If you later make that choice stricter, the level is lowered to match. Making it looser
  raises nothing; raise the level itself.
- **In the edit sheet** a level is saved with Save. On "How it works" and on the connection it applies at once.
- **Two accounts of one app:** agents use the default one, which is the oldest until you choose another. If you
  remove it, the next oldest takes over.
- **Broken connections** are listed first, with Reconnect. A connection that can only send says so.
- **Scheduled runs** do not get tools their server does not describe.

For accounts that Mercury copies from (Mercury mind, Connections): documents that could not be copied are listed
with the reason and Retry, and every sync asks for them again. A first copy that is not complete after a day says so and starts again. Disconnecting
keeps the copies; choose which to move to the trash there. Locked copies are not listed and stay.

## Off until you turn it on

| What | Where to turn it on |
|---|---|
| Cloud AI models | Mercury mind, Connections, Models |
| Connected apps and your own servers | Settings, Connections, then choose how far each agent may go |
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
