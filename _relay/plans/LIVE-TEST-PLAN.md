# Live test of the installed Mercury app

Prove each feature in `/Applications/Mercury.app`, not only in unit tests. Record PASS, FAIL or BLOCKED with evidence (picture, response, file on disk) in `_relay/evidence/RESULTS.md`. Fix a FAIL with a failing test first, rebuild, and repeat that row.

## Safety
- Use a separate test vault, never Tony's notes: `open -n --env MERCURY_VAULT="$HOME/Mercury-Test" --env MERCURY_STATE_DIR="$HOME/Mercury-Test-State" /Applications/Mercury.app`. Confirm in Settings, Storage that the test folder is shown before writing anything. Then leave the normal app open for Tony.
- All content is invented and labelled "Test".
- No message, mail, post or push to a real service. No password or key typed by an agent.
- Real accounts (Google, Microsoft, Slack, Notion, GitHub, Linear) need Tony to sign in. Until then their rows are BLOCKED, and only the local stand-in is proven.
- macOS permission windows, Touch ID and login items are Tony's to answer.
- Connecting Claude Desktop edits its settings file. Ask Tony first and back the file up.

## A. Sections to create
| # | Create | Proof |
|---|---|---|
| A1 | Workspace "Test Studio" | Survives quit and reopen |
| A2 | Three agents: Researcher, Bookkeeper, Writer | Each answers in its own chat |
| A3 | Room "Test launch" with all three and a brief | Lead posts, others reply |
| A4 | Folders "Test/Plans" and "Test/Finance", ten notes with links, one locked | Files are in the same folders on disk. The locked text is not readable on disk or in search |
| A5 | Pages, tasks, todos, a promise, a meeting note, an orb, a skill | Each opens, edits, undoes, deletes to trash and restores |
| A6 | Schedule every few minutes | Runs once per time, also after a restart |
| A7 | Workflow with an approval in the middle | Nothing happens before approval |

## B. Features
| # | Check |
|---|---|
| B1 | Import of txt, md, csv, docx, xlsx, pdf, html, zip. Import twice, no duplicates, correct folders. Damaged and password files are refused in plain words |
| B2 | Connected folder: add, change and rename a file outside Mercury. Save to a folder only after approval |
| B3 | Search, Brain review, sources and citations |
| B4 | `/collections`, `/revenue`, `/month-close`, `/weekly-numbers` with a small invented CSV. Check totals by hand |
| B5 | Page edits: `/append`, `/replace`, `/rewrite`, history, conflict from two windows |
| B6 | Website reading from a local test page. Private and metadata addresses are refused |
| B7 | Exports: open each file in its own app |
| B8 | On-device only: a listener receives zero requests |
| B9 | Quit during a run, open again: honest state, nothing twice |
| B10 | Tidy folders: preview, move, undo |
| B11 | All Settings pages, keyboard use, light and dark, narrow window |
| B12 | `docs/MAC-CHECK.md`, 26 steps |
| B13 | Models: Ollama is installed on this Mac but was not answering on 22 Dec. A real model run needs it started and a model present. Without it say BLOCKED |

## C. MCP
| # | Check |
|---|---|
| C1 | Mercury as a server: start `mercury-desktop mcp --vault <test vault>`, send `initialize`, `tools/list`, then call every tool. Append only: overwriting and deleting are refused. A locked note never appears |
| C2 | HTTP MCP with a client token: read access, write access, revoked token |
| C3 | Mercury as a client: a small local MCP test server. Add, list tools, call one after approval, refuse one, error, time out, slow start, disconnect, reconnect |
| C4 | Token safety: edit the saved address by hand. The token is not sent. Try the forged `url_sealed` value too |
| C5 | Local program tools: add, approve, call, stop, no process left behind |
| C6 | Every entry in the app directory opens, explains what it needs and fails politely without an account |
| C7 | One real connection per provider, after Tony signs in |
| C8 | Claude Desktop reads a test note through Mercury, after Tony agrees |

## End
A table of all rows with result and evidence. Say what was not proven. Ask Tony before removing the test vault.
