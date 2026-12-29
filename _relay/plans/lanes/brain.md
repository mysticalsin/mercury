# Lane brain

Not started when this was written. Base it on the newest `tony/integration`.

LANE: what the company knows. Goal: agents find the right fact by meaning, the person sees where it came from, and large folders just work.
Files: crates/crew-core/src/{brain.rs,folders.rs,folder_sync.rs,folder_io.rs,note_checks.rs} and new modules, crates/local-brain-server/src/search_model.rs, apps/desktop/src/shell/{brain,brain-data,sources,knowledge,add-knowledge,folders,folder-picker,people}.js, docs/{user,security}.md.
DECISIONS
- Search in saved knowledge joins words and meaning. Meaning uses the same on-device model that note search already uses, when it is installed; otherwise words only, and the screen says so. The permission filter runs before ranking. The index is kept up to date in small steps away from the interface.
- When sources disagree, the company's own website comes first, and the result says "from your website".
- Reading a whole site: the person chooses up to 20, 50 or 200 pages; one request at a time, same site only, can be stopped and resumed, with a list of the pages that could not be read and why.
- Old Word, Excel and PowerPoint files and ZIP files are refused with the name of the format to save them as.
- When several files are added, each stands on its own, and the end shows which were refused and why.
- Pictures get a written description by itself when a model on this Mac can see pictures; with a cloud model only when the person has allowed that for knowledge; otherwise they wait in To review as today.
- Deleted shared knowledge can be restored for 30 days.
- Sources also lists connected apps, marked "Read live" or "Copied", with their state and last copy. Disconnecting asks whether to keep or remove the copies and says how many there are; keeping is the default. A sign-in that ran out shows Reconnect in place.
- Folders: up to 100,000 entries, limited by storage instead of a small number of files. The walk is incremental and light on memory. The picker shows the room used and left and names the subfolders it did not take. When the room is full, copying pauses until the person goes on.
- An agent asked in plain words to write into a connected folder uses the existing card; replacing a text file shows the change first and keeps the old copy for Undo.
- A person's entry can name the agent that handles contact with them. A forgotten contact leaves only a salted fingerprint, so that an automatic source does not bring them back; adding them by hand works.
- Each agent and room lists its files with type filters, including what the agent saved in its own folder, with "Show in Finder" through the existing native call.
- Lines of the company brief can be drawn from documents: each shows its source and waits for the person's yes.

## Behaviours

### brain-4 (partly, size M)
Behaviour: Brief answers are lines pulled automatically from any document or note, each showing where it came from.
Mercury today: Only items a person filed into that slot appear; nothing extracts answers from documents.

### brain-6 (partly, size M)
Behaviour: Agent search over the Brain matches by meaning as well as by keyword.
Mercury today: Agents can search vault notes by meaning (once the local model is downloaded) in their owner's private chats, but saved Brain items are ranked by shared words only.

### brain-59 (partly, size S)
Behaviour: A failed sync shows the reason, retries by itself and offers Retry now; a lapsed sign-in asks to reconnect.
Mercury today: The reason is shown, retries are automatic and Sync now retries, but a lapsed sign-in only shows a message naming a Reconnect button that the connected card does not have.

### brain-62 (partly, size S)
Behaviour: Disconnecting a synced source keeps its copies, and they can also be deleted, permanently and after a confirmation.
Mercury today: The server can keep or remove copies, but the screen only offers Disconnect, which always removes them and does not ask for confirmation.

### brain-73 (partly, size S)
Behaviour: From a personal chat an agent can write a new file into a connected folder and lists it as chat-created; shared work is not allowed to.
Mercury today: Works through the /save command or its form, with the person supplying or attaching the text; a plain request does not make the agent write a file into the folder.

### brain-7 (missing, size S)
Behaviour: Search favours the company website, which outranks older uploads that disagree with it.
Mercury today: Ranking is word score then recency; the company website gets no preference.

### brain-17 (partly, size S)
Behaviour: Whole-site reading covers as many pages and sites as the plan allows.
Mercury today: A site read stops at 20 linked pages.

### brain-23 (partly, size S)
Behaviour: Legacy Office formats and ZIP files are not indexed, and the refusal tells the person which newer format to use.
Mercury today: The Brain upload form refuses .doc, .xls, .ppt and ZIP as unsupported without saying which format to save instead.

### brain-26 (partly, size S)
Behaviour: Every uploaded image automatically gets a written description so its content can be searched.
Mercury today: A description is typed or requested per image from To review; it is not automatic.

### brain-28 (partly, size S)
Behaviour: When a batch ends, it names each file that was refused and why, while the others still upload.
Mercury today: The first failing file stops the batch; there is no end summary of refused files.

### brain-43 (missing, size M)
Behaviour: A deleted shared note can still be restored from the memory history.
Mercury today: Deleting knowledge removes the record; no restore of a deleted note is offered.

### brain-51 (partly, size M)
Behaviour: Sources also lists every connected app, marked read live or kept as a copy, with its health and last sync.
Mercury today: Copied apps show last sync and errors on the separate connections screen, but Brain Sources does not list connected apps or mark them as read live versus copied.

### brain-66 (partly, size M)
Behaviour: Very large folders are supported, on the order of a hundred thousand entries.
Mercury today: Limits are 1,024 items, 256 chosen files and 100 MB in total.

### brain-74 (partly, size M)
Behaviour: An agent can replace an existing folder file when explicitly asked.
Mercury today: An agent the person gave the Computer ability can replace a text file after approval; the folder save only creates new files, and PDF or Word files cannot be replaced.

### brain-x2 (missing, size S)
Behaviour: A person's entry indicates which agent handles contact with them.
Mercury today: The people directory shows relationship filters and entries, with no agent assigned to a contact.

### brain-x4 (partly, size S)
Behaviour: Each agent and room has a file list with type filters that also includes what a local agent saved in its own folder, with a button to open that folder in Finder.
Mercury today: The panel lists saved files with type chips, but files in the agent's own working folder are not listed and there is no Finder button for it.

### company-139 (partly, size S)
Behaviour: After a contact is forgotten, only a fingerprint is retained so automatic feeds cannot bring them back.
Mercury today: Forget deletes the contact but keeps no suppression mark, so a later read can add them again.

### changelog-278 (missing, size M)
Behaviour: A connected folder holds up to 100,000 items, limited by storage rather than small file and size caps.
Mercury today: Caps of 1,024 items, 256 files and 100 MB.

### changelog-279 (missing, size M)
Behaviour: The folder picker shows storage left and names subfolders it did not list; a full store pauses sync until resumed.
Mercury today: No storage meter or pause-on-full.
