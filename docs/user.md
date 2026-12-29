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
   - **About you.** Your name, what agents call you and your role. It also says what stays on your Mac.
   - **Your company.** Administrators only. Its name and website, if you want. Its public pages are read only if you tick that.
   - **Here is what I learned.** Correct it. Agents are told only what you keep.
   - **How agents think.** "Local tools" is chosen at first. It is not an AI model: it searches your notes, fills in
     drafts and saves files with commands that start with `/`. For a model on your Mac, install Ollama or LM Studio,
     add a model there and press "Check again".
   - **Apps.** Which apps you use. This only suggests agents. Nothing is connected.
   - **Mac permissions.** All optional. macOS asks only when you press a button.
   - **Your first agents.** Pick kinds of work, then up to five agents. If this Mac keeps chats of coding
     assistants, you can let Mercury suggest agents from them. Nothing in them is opened before you agree.
   - **Your first task.** It waits in the chat until you press Send.

   For another model, open Settings, Models and keys after setup. There you can add your own API key, or use the
   Claude Code or Codex plan you already sign in to on this Mac. Turn off On-device only
   under Mercury mind, Connections, Models for any model that does not run on your Mac.
3. Add a file with the + in the chat and ask about it.

## Everyday use

- **Agents:** chat with Mercury and your other agents. Press ⌘J to hire another, ⌘K to search and ⌘N to capture a note.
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

## Work that repeats, and what needs you

**Set up a schedule.** In New schedule, describe it in one sentence and press Fill in, or ask an agent in chat. Mercury proposes the name, instructions, time in your time zone, agent, model, whether to look first, whether to ask you first and how many runs a day, each with a short reason. Cost is shown only when a price is known. Change anything before you save.

**Look first.** Name web pages, connected folders, files, saved knowledge or your notes. Before each run Mercury compares them with the last time. If nothing is new, the run is skipped and the log says so. You can also ask for at least one full run a day. The look asks no model and changes nothing.

**Sleeping tasks.** A task can wait for a date, your reply in its chat, or a change in a page, folder or file, for at most 31 days. A page is only watched when you wrote its address in the request. It is not watched while On-device only keeps this Mac from reading it. The task keeps what it knew, survives a restart, holds no place in the queue and does not keep the Mac awake. Use Wake now or Stop.

**How a schedule is doing.** Working, Waiting for you, Waiting for this Mac, Stuck (Retry), Missed while the Mac was off (Run now), Paused or Next run at.

**Needs you.** The first entry says what to do. Less urgent ones are folded under Later. Failed runs from the last three days, schedules that stopped themselves and stuck work are listed too. A schedule you paused is not listed. Each entry's menu can put it off, pin it, open where it came from or, where it makes sense, mark it done, dismiss it or hand it to an agent with a note. You can undo. A request can also be refused from the menu, after you confirm; that cannot be undone.

**Things in your connected apps.** In the menu of Needs you, "Look in connected apps" switches on "Look for things
that need me" for one account at a time: Gmail, Outlook, Google Calendar, Slack, GitHub, GitLab or Jira Data Center.
Nothing is read before that. Mercury then lists what is addressed to you and has no answer: a question in a mail, a
mention or a direct message that asks something, an invitation you have not answered, an issue assigned to you or a
review asked of you. Newsletters, notices and mail where you are only in copy are left out. It reads the newest of
each kind, not everything: 20 conversations in Gmail, 40 mails in Outlook, 15 mentions and 20 direct messages in Slack,
30 issues and 30 reviews, 50 calendar events. What is already listed stays until it is answered or gone there, or a mail
or message is older than 14 days. So something older than the newest may not be found when you switch an account on.
GitLab is read only when it is connected with a token. It looks at most once an
hour while Mercury runs and your Mac is awake, and when you press "Check now" (once in two minutes, 30 times a day).
If it could not look, the list says since when.

A model on your Mac may set aside what does not need you. A cloud model does so only where you allow it for that
account. Each entry can be opened where it came from, marked done, dismissed or muted. After two dismissals Mercury
offers to mute the sender, after three the company's domain. Everything set aside or muted is listed on the same page,
where you can bring it back.

"Draft a reply" on a mail makes an ordinary mail card with your words, or asks your lead agent to write one. A reply to
a message or an issue is written by the lead agent, which needs to be allowed to use that app, and waits on a card.
Nothing is sent until you press. Microsoft Teams, Linear, Jira Cloud and CRM records are not read this way. Switching
an account off, or disconnecting it, removes its entries.

**Calendar.** In Settings you can create a private address for a calendar app on this Mac. It gives the names and times of the next 60 days. Only apps on this Mac can read it, while Mercury is open. You can reset it or turn it off.

## Mail an agent writes

Ask an agent to write an email and it waits on a card: the account it goes from, To, Copy, Blind copy, Subject and
the text, as they will arrive. "Edit" changes any of them, and the agent sees your words the next time you ask it for
a change. A newer version from the agent closes the older card as replaced.

- **Send** goes from your own connected Gmail or Outlook account, only when you press it. No schedule and no agent
  sends a card, and there is no "send all".
- **Save as draft there** puts it into that account's drafts, with a link.
- **Without an account** you can copy it or save it as a file.
- **A connection that can only send** says so. Reconnect it to save drafts there and to look in Sent.

The card then says what happened. "Sent" comes with a link where the service gives one. "Not sent" says why and
offers "Try again". "Not certain whether it was sent" means the answer was lost: press "Check again", or look in Sent
yourself, then choose "It was sent" or "Send again". "Close without knowing" puts the card away and claims neither. A
card is never sent a second time by pressing twice or by restarting Mercury.

Locking a note also hides the cards written from it: they cannot be retried, restored or sent while it is locked.

A reply stays in its thread when it goes from the account the mail was read in. From another account it goes as a new
mail.

## What Mercury knows

- **Search by meaning.** Agents search saved knowledge by words and, when the on-device search model is installed,
  by meaning. Brain, Sources says which of the two is in use. Only what the agent may read is searched. When your
  company website and another source disagree, the website comes first and the answer says so.
- **Websites.** For a whole site, choose up to 20, 50 or 200 pages. Pages are read one at a time and only from that
  site. You can pause and resume, and the website's page lists what could not be read and why.
- **Files.** Several files can be added at once. Each stands on its own, and the ones refused are named with the
  reason. Old Word, Excel and PowerPoint files and ZIP files are not read: save as .docx, .xlsx or .pptx, or unzip.
  A document that is damaged, asks for a password or is too large to read is kept without its words. The window and
  the file say which of these it is and what to do.
- **Passwords in your notes** stay as you wrote them, and Alerts names the note. A line such as "Wifi password: …" is
  blanked in what an agent, a model, an AI tool, an export of your notes or your company gets. Mercury knows it by the
  word password before a colon or an equals sign. Keys and tokens it knows by their form are not kept in a note at all.
- **Pictures.** A model on this Mac that can see pictures writes a description by itself. A cloud model does so only
  after you allow it under Brain, Sources, and only for pictures you add by hand after that yes. Pictures already
  waiting and pictures from connected folders are not sent to it. The picture then waits in To review.
- **Company brief.** An empty part of the brief may offer a line from one of your documents. It names the document and
  is saved only when you press "Use this line".
- **Contacts.** A person's entry can name the agent that handles contact. A contact you forget is not brought back by
  an automatic source. Mercury keeps only a scrambled fingerprint for this. You can still add the person by hand.
- **Deleted shared knowledge** can be restored from To review for 30 days.
- **Connected apps** are listed under Sources as read live or copied. Disconnecting asks whether to keep the copies or
  remove them, and keeping is the first choice.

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
  file with values only, or an Excel file that keeps your formulas.
- **From a file.** Open a CSV or Excel file and choose "Make an editable table". An Excel formula comes over as
  the value it last had. Open a text, Markdown, Word or HTML file and choose "Make an editable page". The original
  stays as it was.
- **Any file** up to 100 MB can be kept and downloaded. A kind Mercury does not know is never opened, run or read
  by an agent.
- **Real files on request.** Ask an agent that may create Artifacts for a Word file, a spreadsheet, slides
  (PowerPoint) or a PDF. The file goes into Files, only you can see it, and the reply shows it. Slides use one
  plain layout with a title, points, tables, pictures from Files and speaker notes. A spreadsheet keeps numbers
  and dates as such. Only the formulas listed above are formulas, anything else stays text. Links in a file are
  written out as text.
- **Slides that play.** An agent can also save a page that starts with "#!slides" or "#!play", with "---"
  between slides. A block fenced as "notes" holds what to say.
- **Folders** put your pages in your own order. They change nobody's access. Deleting one moves what was inside up.
- **Folders on this Mac.** A connected folder may hold up to 100,000 entries. You can choose up to 2,000 files and
  500 MB from one folder; they are copied a hundred at a time. A folder with many thousand entries is checked less often; Sync now checks it at once. The picker shows how much Mercury holds and how much room is left, and names the
  subfolders you left out. When the Mac is nearly full (less than 2 GB free), copying pauses until you choose Resume.
  Ask an agent in plain words to save a file into a connected folder: a card shows the change first, and Undo puts
  the old copy back. An agent's Files panel lists what it saved in its own folder, with "Show in Finder".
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
  In a directory app, reading runs. Changing follows the agent's setting. Sending, deleting and paying always
  ask, and there is no way to switch that off. What would be sent is on the card, word for word. A tool whose kind nobody can tell counts as Everything.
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
| An agent using other apps, with your approval for each step | Turn on Hover, then tick "Use other apps on this Mac" for that agent |
| Speech models for dictation and meetings | Downloaded only after you agree |
| Notch and notification banners | Settings, Notch and Notifications |
| Opening Mercury at login | Settings, Devices |

The agent dock at the edge of the screen is on from the start. Turn it off under Settings, Agent dock.

## Rooms: who does the work

- **Say it once.** A message in a room that names nobody goes to the lead, which answers or passes it to the member
  who fits best. The room says so in one line, such as "Mercury asked Nora". A name you write always wins. A request
  goes through at most three agents after the lead, is passed on at most six times and never goes back to someone who
  had it. With a model that cannot use tools the lead answers itself.
- **Plans.** For a larger job the lead can put a plan on a card: up to eight tasks, who does each, what comes first
  and how you can tell it is done. Edit the lines, then start it. Nothing runs before that. Tasks run side by side up
  to the room's limit, a person's task is a room task that is followed up daily, a late one is mentioned once, and each
  agent's result is checked against its own line. One report ends it: done, missing, failed. A plan goes on after a
  restart, and Stop ends all of it. "Plan first" (`/plan-first`) does the same in your own chat, where a task for you
  stays yours.
- **Helpers.** An agent allowed to delegate can start up to four temporary helpers for parts that stand alone. Each
  sees only its part, can read but change nothing, takes at most 20 steps and 10 minutes, and cannot start helpers.
  Their steps show under the reply.
- **Ways of working.** Besides Department, ask the lead for `/way content`, `/way client` or `/way money`. Each puts
  its steps on a plan card, with your yes as a step where one is needed. A weekly money check can be added as a
  schedule, switched off until you switch it on.
- **Rules.** Say "From now on ..." and the owner can make it a rule of the room; others can propose it. "Rules and
  history" shows who changed what and when, and the owner can restore an older text. The owner can add a weekly
  review: it reads the week's refusals and feedback and proposes rules on one card. With nothing to read it does
  nothing.
  A new rule stops replies that are being written. Schedules stay on, and a plan goes on with the new rules.
- **Holding an agent lower.** In Members and settings the owner can give an agent a stricter setting for this room.
  A room never gives an agent more than its own setting.
- **Outside agents.** In Members and settings the owner can invite an outside agent that is already connected under
  Connections. A message that starts with @ and its name is shown on a card; it is sent only after your yes. It sees
  nothing else from the room.
## An agent in other apps

Once Hover is on and an agent has "Use other apps on this Mac", you can ask it in your private chat to do a task in
another app.

- It first shows a numbered plan. Steps that send, delete, buy or change something are marked.
- Each step then asks, in the chat and in the notch, with "One time" and "No". A risky control that was not in the
  plan is named on its card.
- While it works, a small Mercury pointer with a few words shows where it is. You can also ask it to show you where
  something is, and it points without pressing.
- It presses controls directly where it can, so your own pointer stays put. Typing moves it, and the card says so.
  The app it works in comes to the front.
- A step is ticked only after the window shows the change. Otherwise it says it could not confirm it.
- With or without a yes, it never empties the trash, erases, quits apps, closes windows or tabs from a menu, pastes,
  uses the Apple menu, or touches passwords, password managers, the Keychain, security settings, terminals or login
  windows. If typed text includes Return, its card says so, since that may send it.
- Stop, Escape twice or using your mouse ends or holds the step.

## Working with others

- **Invitations** need a Mercury that runs on a server. On one, they are open for seven days. Join, decline, or choose "Not now" to be asked again at the next start.
  An invitation shows only when you are signed in with the address it was sent to.
- **Touch ID:** before deleting a workspace or your account, exporting everything, changing roles, removing people,
  restoring a backup, making or changing a key for another program, signing in again to a connected account, and
  replacing or removing a stored key, the Mac app asks for Touch ID or your Mac's password if you last passed
  more than ten minutes ago. The owner can switch this off under Settings, Privacy.

## Sending to your company

- **Send to** (beside a note, a meeting, a Brain item or a file) shows what will leave before it leaves. Untick a
  line to leave it out. A line that looks like it gives a password away starts unticked. Keys that Mercury knows by
  their form are cut; a password written in words of your own is not recognized, so read what you send.
- **A file that goes whole**, such as a Word file, cannot be cut. It is refused if a key or the name of a locked
  note is anywhere in its text, comments or properties. Pictures and objects placed inside
  it, PDF files and other kinds that Mercury cannot open are not checked, and the page says so.
- **From a locked note:** if an agent wrote a page or a record from a note that is locked now, sending it takes a
  tick of its own, and moving the workspace leaves it on the Mac and names it.
- **Sent again,** it starts where it went last time. A Brain item keeps its area there; notes and meetings go
  under Learnings. When both sides changed, the older version is kept and marked.
- **Moving a workspace** copies what the list says. The saved conversations of runs never go. What you typed in
  chats and schedules goes as you typed it, also names of notes you have locked since.

## Folders kept in step with your company

On the Company page, "Notes in step" keeps a folder you choose the same on this Mac, the server and your other Macs.

- **Renaming** a file or a folder renames it on the other side too, also when only capitals or accents change. It
  leaves no copy in a trash. An earlier text of a note stays in the note's history.
- **Deleting** moves a file to the trash of the other side. More than 20 files and more than a quarter of the folder,
  counted over 24 hours, waits for your yes.
- **Locked notes** travel locked. A note locked on another computer is still open on this Mac until you answer: remove
  the open copies, or keep them here, where they are sent nowhere. All such notes are one question, also when the lock
  was your own.
- **Text that the server replaces** stays in the note's history for 30 days. The last words you wrote on this Mac
  stay there however much arrives later.

## Your data

"Export everything" (Settings, Privacy) makes one zip. Its README explains every part. A file that is too large or
cannot be read is left out and named in `left-out.md`.

Notes are plain files in your Mercury folder. You can open them in Finder or Obsidian. What is stored, what is
encrypted and how to delete it: [security.md](security.md).
