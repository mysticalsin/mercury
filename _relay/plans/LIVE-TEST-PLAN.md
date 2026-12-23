# Live test of the installed Mercury app

Prove each feature in `/Applications/Mercury.app`, not only in unit tests. Record PASS, FAIL or BLOCKED with evidence (picture, response, file on disk) in `_relay/evidence/RESULTS.md`. Fix a FAIL with a failing test first, rebuild, and repeat that row.

## Safety
- Use a separate test vault and state folder, never Tony's notes: `open -n --env MERCURY_VAULT="$HOME/Mercury-Test" --env MERCURY_STATE_DIR="$HOME/Mercury-Test-State" /Applications/Mercury.app`. Both are needed: with only the vault, Mercury refuses to open, because the agents and chats would be shared.
- The test copy has its own single instance, device settings, web storage and ports (47210 to 47219), and may run beside the normal app. It does not offer Open when you log in. Confirm in Settings, Storage that the test folder is shown before writing anything. Then leave the normal app open for Tony.
- **The Keychain is still shared** (service `dev.rain.mercury`). In the test copy, do not connect, save or disconnect any key or account that the normal app uses until `crates/guard/src/secrets.rs` gives a test copy a service name of its own.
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

## Mac suspicions
Not settled by reading the code. Run `/Applications/Mercury.app/Contents/MacOS/mercury-desktop` from Terminal to see its log and any crash text.

| Suspicion | How to check | Fix if it is true |
|---|---|---|
| The DMG step of `pnpm tauri build` (it scripts Finder) fails, so `mac-open.sh` stops before installing | Read the end of the build output | Build with `--bundles app`, or set `CI=true` |
| Dock or notch do not show over a full-screen app, because Mercury keeps its Dock icon (Regular activation policy) | MAC-CHECK step 9 | Accessory policy while the workspace is hidden |
| Quit from the Dock icon does not ask first (the question is added to the app delegate at run time) | MAC-CHECK step 8; the log says "will not ask first" if adding it failed | Provide the delegate method another way |
| App Nap delays schedules while Mercury is only in the menu bar and keep-awake is off | Close the window and run A6 for 10 minutes | `NSProcessInfo beginActivity` while work is scheduled or running |
| The notch is misplaced when the notched screen is not the main display | Make an external display the main one, turn the notch on | Treat `auxiliaryTopLeftArea` as local to its screen |
| An empty Touch ID reason raises an exception. No control calls it yet | When a control exists | Refuse an empty reason |
| The microphone is unavailable to the page on `http://127.0.0.1` | MAC-CHECK step 17 | Depends on the error |
| Escape after Option-Space, and focus staying with the other app when Mercury starts, were fixed by reading only | MAC-CHECK step 14 without clicking first; start Mercury and switch away at once | See `show` in `crates/macos-bridge/src/mac/windows.rs` |
| Dock badge (now requested with the notification permission) | Allow notifications, then let a task wait for you | An app that already answered has to turn on badges in System Settings |

