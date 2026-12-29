# The last abilities

Two parts: what is still missing from the app Mercury is measured against, and the ideas from its makers' newest videos and posts. Everything is written with our own code, words and look. Nothing of theirs is copied, opened or read inside.

## Being built now

These seven started on 23 December 2026 on the joined code. Their full lists with every behaviour are in `../lanes/<name>.md`.

| Lane | What you get |
| --- | --- |
| `apps` | One list of connections, several accounts per app, what each agent may do with each app, own servers that agents can really use |
| `schedules` | Set up in one sentence, does nothing when nothing is new, tasks that sleep until something happens, a short honest list of what needs you |
| `brain` | Search by meaning in the company Brain, whole websites, large folders, restore for 30 days |
| `rooms` | The lead really leads: passes work on, shows a plan, uses helpers, reports what came out |
| `mail` | A mail you can edit, send from your own account, and know for certain whether it went |
| `office` | Real Word, Excel, PowerPoint and PDF files on request |
| `control` | An agent works in another app while you watch every step |

Starts when `mail` and `schedules` are joined: `inbox`, one honest list of things in mail, chat, issues and calendar that need you.

Not built until Tony decides (D14 to D16 in [README.md](README.md)): agents in rooms that use connected apps, a model chosen by itself for each request, website sign-ins filled in by the agents' browser. A wake phrase is left out.

## Ideas from the videos, in our own way

Watched or read on 23 December 2026. The links are for whoever builds this: look, then make our own.

| Seen | Our version | Ticket |
| --- | --- | --- |
| [5 October](https://x.com/omarships/status/2107245849344421931): "Are we ready?" is answered with what is done and the proof, then a few decisions | "Are we ready for ...?" reads tasks, records and rooms, shows what is done with its proof, what is missing, and at most three decision cards | L1 |
| [8 October](https://x.com/ahmadafterhours/status/2108325993979277417): small screens made for one question, then gone | Screens on request, made only of our own building blocks | L2 |
| [24 November](https://x.com/omarships/status/2125341810981732658): a renewal is due and nobody is on it; the right colleagues get prepared pieces; then "do this for every renewal" | A date nobody works on is noticed (B8). Prepared pieces go to the person who decides (L3). Repeat for all of a kind (L4) | B8, L3, L4 |
| [19 December](https://x.com/omarships/status/2134423261605679433): "What needs me today?" gives three things with one next step each; a map of who decides what; a history of what was set aside by itself, with Restore | At most three first things (B8), who decides what (L3), a history of everything Mercury set aside, with the reason and Restore (lane `schedules`) | B8, L3 |
| [20 December](https://x.com/Agently_AI/status/2134732046970839230): several threads for one job, fewer questions for plain reading, the chosen model stays | Several threads from one request, side by side. Reading asks no more than today | L5 |
| [21 December](https://x.com/omarships/status/2135185674730889675): an agent has a seat under a person | Seats: an agent sees what its person may see for this job, takes work from them and hands it back for a look | L6 |
| [21 December, article](https://x.com/ahmadafterhours/status/2135161095933263909): one card has one owner, "done" means seen working, lessons become rules | A board per room, "done" needs proof, what came back is counted, a lesson can become a rule | L7 |
| [22 December](https://x.com/ahmadafterhours/status/2135496541859398132): work goes plan, build, check, back, pass; in the morning only three of a thousand need you | Maker and checker, two checkers on different models if you have them, one decision card with for and against, and "let this room decide next time, up to ..." | L7, L8 |
| [22 December](https://x.com/omarships/status/2135553204205330694): work that only looks done | Proof of done on every finished piece | L7 |

## Tickets

### L1 "Are we ready?" (M)
- **Do:** a question about a project, launch or day gives one answer: done (each with its proof: file, message, page read again), open (who, until when), blocked (why), and at most three decision cards. Built from tasks, records and rooms, with a model only for the words.
- **Tests:** a task without proof is never shown as done; nothing found says so. **Needs:** B6, B8, L7.

### L2 Screens on request (L)
- **Do:** "show me my week", "compare these offers", "find a time": the answer is a small live screen from a fixed set of blocks (list, table, week, number, line or bar chart, card, slider, choice, mail draft, sources). The model gives data and arrangement only, in a checked form; it can never bring code, styles or addresses. Every number links to its source, a changed slider asks again, it can be kept on the canvas or goes away with the chat. The present `/api/genui` and its views are the base.
- **Files:** `local-brain-server/src/lib.rs` (genui), new `crew-core/src/screens.rs`, `apps/desktop/src/shell/screens.js`, `mercury/views/GenUI*`.
- **Tests:** a wrong or hostile form is refused and the plain answer is shown; numbers without a source are marked; works by keyboard and with a screen reader.
- **Acceptance rows:** K09. **Needs:** B2. **Lane:** `screens`.

### L3 Who decides what (M)
- **Do:** a page with short rules: this kind of thing (refund, discount, contract, publishing), up to this limit, this person or this agent decides, and who steps in when they are away. A decision card goes to that person, says why it came to them, and carries the prepared pieces. Rules can be proposed from what people decided, never switched on by themselves. A limit is checked in Rust when the action runs, not only when the card is made.
- **Tests:** amounts over the limit always reach a person; no rule: the owner; a rule can never allow more than the agent's own permission. **Needs:** lanes `rooms`, `schedules`. **Lane:** `decide`.

### L4 The same for all of them (M)
- **Do:** after one finished piece of work: "do this for every ...". Mercury lists what it found (31 renewals), the person ticks, sees one example, starts. It runs a few at a time, stops at the first surprise if wanted, keeps its place after a restart, and ends with one table: done, skipped with reason, needs you. What sends or pays asks once per item, or for the ticked list as a whole when each item is shown.
- **Tests:** none is done twice after a restart; a changed list is asked again; Stop stops. **Needs:** lanes `rooms`, `mail`. **Lane:** `decide`.

### L5 Threads side by side (S)
- **Do:** one request with several jobs opens several threads that run at the same time, with one line each in the main chat; the picked model stays for the chat.
- **Needs:** lane `rooms`. **Lane:** `decide`.

### L6 Seats (M)
- **Do:** an agent can sit under a person of the workspace: it sees for its job what that person may see and switched on for it, takes work from them, hands it back for a look, and is shown under them in the org chart. The person can take the seat away at once. Useful with the server; on one Mac it is the present behaviour.
- **Tests:** never more than the person has; taken away means stopped. **Needs:** S5. **Lane:** `server-apps`.

### L7 Board, proof and checking (L)
- **Do:** each room has a board: to do, working, checking, came back, done. One card, one owner. "Done" needs proof that fits the kind of work: the page read again, the file opened again, the sent mail found in Sent, a test that ran. A checker is another agent, with another model if there is one, sees the task and the result but not the maker's explanations, and may send it back with a reason, at most three times, then a person decides. Numbers are only what can be counted: finished, came back, waiting for a person.
- **Tests:** no proof, no done; the maker cannot check its own work; the third return goes to a person. **Needs:** lane `rooms`. **Lane:** `board`.

### L8 One decision, well put (S)
- **Do:** a decision card says what is decided, what happens with yes and with no, what speaks for and against with who said it, the agreed suggestion, and has Yes, Not now, Ask them, plus "this room may decide this next time, up to ..." which writes a rule of L3.
- **Needs:** L3, L7. **Lane:** `board`.
