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
