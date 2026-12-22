# Coverage map

Every area in the seven inventories, 1521 rows in all, and where [ACCEPTANCE.md](../ACCEPTANCE.md) tests it. A letter means the whole section.

**How far to trust this:** it maps areas, so it shows that no area was forgotten. It does not show that every single row has its own check. Before a package is called finished, its builder walks the rows of its areas and marks each one built, or left out with a reason.

## agently-app

| Area | Rows | Tested by |
|---|---|---|
| Account and session | 5 | D03, D04. Hosted sign-in is left out, see PLAN.md section 3 |
| Environment and identity | 2 | A09, A10, S09 |
| Updates, install and setup | 23 | S11, D01 |
| Onboarding and permissions | 8 | D |
| Deep links and sign-in | 6 | C10 |
| Main window | 34 | B, C |
| Menus, tray, badge | 4 | P06, C04 |
| Notch | 46 | P01 to P04, P08 |
| Dock (edge tab) | 10 | P04, P05 |
| Voice (Linus) | 28 | M05, M11, N10 |
| Companion | 1 | Not built: unused code in Agently itself |
| Stage (legacy card column) | 2 | Not built: unused code in Agently itself |
| Appearance | 1 | B. The app icon picker is left out, decision D3 in PLAN.md |
| Languages | 1 | Q04 |
| Permissions and approvals | 57 | G |
| Agent permission gate | 15 | G |
| Mac app control | 14 | N05 to N09, N17 |
| Mac control engine | 17 | N05 to N09, N17 |
| Mac actions | 17 | N05 to N09, N17 |
| Agents and providers | 66 | F |
| Background commands | 6 | G09 |
| MCP servers | 5 | R01 to R04 |
| Agent browser | 19 | O01 to O03 |
| Vault (hardware keys) | 5 | A15 |
| Vault secrets for agents | 4 | A15 |
| Needs you and notifications | 6 | H06, H08, P07 |
| Notifications, quiet hours, presence | 8 | P07 |
| Schedules | 6 | H04 to H07 |
| Rooms | 7 | H01 to H03 |
| Marketplace and import | 7 | E02, E03 |
| Brain and connectors | 8 | I |
| Folder sync to Brain | 11 | I04 |
| Files export | 1 | O04, O05 |
| Mac settings, storage, quit | 12 | Q01, Q06, P06 |
| Errors, logs, offline | 5 | F10, F11, S08 |
| IPC surface (window.agentlyDesktop bridge) | 12 | N02, C07. Mercury has its own commands, so each capability is tested through the screen that uses it |
| Legacy code shipped but not wired | 1 | Not built: unused code in Agently itself |

## superwhisper

| Area | Rows | Tested by |
|---|---|---|
| Triggers | 23 | L03, L04 |
| Recording window | 13 | L03 to L06, B07 |
| Audio capture | 13 | L05, L14, M09 |
| Sounds and media | 6 | L18 |
| Modes | 24 | L11 |
| Speech models | 19 | L01, L16, S10 |
| LLM rewriting | 13 | L08, L09 |
| Vocabulary | 8 | L10 |
| Paste and results | 13 | L04, L06, L07 |
| Draw annotations | 3 | L19 |
| History | 13 | L13 |
| File transcription | 2 | L17 |
| Meetings | 22 | M01 to M04, M08 |
| Agents and CLI | 10 | L20 |
| Onboarding and permissions | 4 | D05, L14 |
| Plans, account, admin | 4 | Not built: superwhisper's own plans and accounts |
| Sync, storage, updates, settings | 7 | Q01, Q06, S11 |

## recordings

| Area | Rows | Tested by |
|---|---|---|
| Chat | 5 | F, B07 |
| Panels | 4 | B06, B07 |
| Right strip | 3 | B06, B07 |
| Browser | 2 | O01 to O03 |
| Computer | 1 | N05 |
| Files | 1 | O04, O05 |
| Canvas | 4 | O06 |
| Navigation | 2 | B06, B07 |
| Brain | 4 | I01 to I03 |
| Status bar | 2 | C09 |
| Brain areas | 2 | I01 to I03 |
| Brain upkeep | 1 | I01 to I03 |
| Sheet | 2 | B06, B07 |
| Add knowledge | 3 | I01 to I03 |
| Sources | 2 | I01 to I03 |
| Marketplace | 1 | E02 |
| Artifacts | 4 | O04, O05 |
| Menu | 4 | B06, B07 |
| Brain People | 1 | I01 to I03 |
| Settings | 3 | Q01 |
| Appearance | 1 | Q01 |
| Notifications | 1 | P07 |
| Devices | 1 | Q01 |
| Privacy | 1 | Q01 |
| Notch | 1 | P01, P08 |
| How agents run | 1 | Q01 |
| Connected agents | 1 | E01, E03 |
| Agent dock | 1 | P05 |
| Loading | 3 | B06, B07 |
| Memory/Skills/Apps | 1 | E04, E07 |
| Agent settings | 3 | E04, E07 |
| Model dialog | 3 | F, B07 |
| Drafts | 1 | F, B07 |
| Side chat | 4 | F, B07 |
| Schedules | 2 | H04, H05 |
| Focus | 1 | B06, B07 |
| Window | 1 | B06, B07 |
| Memory | 1 | E04, E07 |
| Rooms | 1 | H01 to H03 |
| New room | 2 | H01 to H03 |
| New agent | 2 | E01, E03 |
| Text input | 1 | B06, B07 |
| Outside agent | 2 | E01, E03 |
| Workspace | 1 | D03, D04 |
| Invite | 2 | D03, D04 |
| New team | 1 | E02 |
| Billing | 1 | Left out, see PLAN.md section 3 |
| Plans | 1 | F12, F13, Q02 |
| Plan sheet | 1 | Left out, see PLAN.md section 3 |
| Providers | 2 | F12, F13, Q02 |
| Sign-in | 1 | F12, F13, Q02 |
| Engines | 1 | F12, F13, Q02 |
| Usage | 1 | Q05 |
| Agent face | 1 | B09. Mercury draws its own faces |
| Thinking | 1 | F, B07 |
| Rail | 1 | B06, B07 |
| Composer | 2 | F, B07 |
| Send | 1 | F, B07 |
| Sidebar | 1 | B06, B07 |
| Colour | 2 | B01, B03 |
| Type | 1 | B01, B03 |
| Layout | 1 | B06, B07 |

## clone-status

| Area | Rows | Tested by |
|---|---|---|
| Setup | 13 | D |
| Workspace | 5 | D |
| Chat | 33 | F |
| Approvals | 7 | G |
| Needs you | 5 | H08 |
| Agents | 13 | E |
| Skills | 2 | E |
| Rooms | 13 | H01 to H03 |
| Brain | 17 | I |
| Artifacts | 4 | O04, O05 |
| Schedules | 8 | H04 to H07 |
| Canvas | 2 | O06 |
| Palette | 1 | C |
| Keys | 2 | C |
| Settings | 13 | Q01 to Q03, Q06 |
| Panels | 5 | C |
| Dock | 3 | P01 to P05, P08 |
| Notch | 13 | P01 to P05, P08 |
| Support | 2 | Q07 |
| States | 3 | F |
| Data | 1 | Q01 to Q03, Q06 |
| Permissions | 14 | G |
| Notifications | 3 | P07 |
| Linus | 2 | F |
| Usage | 2 | Q05 |
| Look | 3 | B |
| Mail | 2 | I |
| Frame | 5 | C |
| Models | 13 | F |
| Performance | 1 | F |
| Screen | 1 | F07, N05 |
| Errors | 3 | F |
| Plans | 10 | F12, F13 |
| Voice | 9 | M05, M11, N10 |
| Telemetry | 1 | A14, Q07. Mercury sends no usage counts |
| MCP | 3 | R01 to R04 |
| Apps | 4 | I |
| Updates | 1 | S11 |
| Teams | 1 | E |
| Language | 1 | Q04 |
| Platform | 2 | S11 |
| Computer | 3 | N05 to N09 |
| Runs | 6 | F |
| Files | 1 | O04, O05 |
| Status | 2 | F |
| Media | 1 | F07, F08 |
| Import | 3 | E |
| Security | 11 | A, G08 |
| Remote | 1 | N16. Agently's own phone app is left out, see PLAN.md section 3 |
| Commands | 1 | G |
| Browser | 3 | O01 to O03 |
| Runtime | 2 | F |
| Dock/notch | 1 | P01 to P05, P08 |
| Marketplace | 1 | E |
| Planning | 1 | F15 |
| Devices | 1 | Q01 to Q03, Q06 |

## mercury

| Area | Rows | Tested by |
|---|---|---|
| CLI | 7 | R07 |
| Build | 1 | S09 |
| Shell | 3 | P06, C, S11 |
| Security | 8 | A |
| Storage | 6 | A01 to A08, K03, K11 |
| Search | 3 | C02, S01, S02 |
| Today | 16 | J01, J02, J11 |
| Living Brain | 9 | J03 to J06, J12, B08 |
| Mind | 9 | J07, J08 |
| Notes | 18 | K01 to K05 |
| Graph | 6 | J13 |
| Meetings | 9 | K07, K08, M |
| Tasks | 3 | K06 |
| Orbs | 7 | K10 |
| Skills | 1 | E07 |
| GenUI | 3 | K09 |
| Alerts | 6 | J14, P07 |
| Onboarding | 1 | D |
| Settings | 8 | Q01, Q02 |
| Chrome | 4 | C |
| Palette | 1 | C |
| Keys | 4 | C |
| Connectors | 12 | I04 to I08, I11 |
| OAuth | 6 | I07, I09 |
| Enterprise | 8 | R05, R06 |
| MCP | 20 | A02, R01, R02 |
| FG Install | 1 | S11 |
| FG Onboarding | 1 | D |
| FG Today | 6 | J01, J02, J11 |
| FG Search | 1 | C |
| FG Nav | 1 | C |
| FG Library | 1 | K02, J13 |
| FG Setup | 1 | D |
| FG Capture | 6 | K04, K05, J02 |
| FG Voice | 2 | M12, L17 |
| FG Brain | 5 | J03 to J06, J12, B08 |
| FG Mind | 3 | J07, J08 |
| FG Recall | 2 | J09 |
| FG Briefs | 1 | J10 |
| FG Speech | 4 | L |
| FG Assistant | 5 | N03, N04, N10, N11 |
| FG Listen | 4 | M01 to M04, M10 |
| FG Sync | 9 | I05, I09, I10 |
| FG Accounts | 5 | I07, I09 |
| FG Data | 2 | I04 to I08, I11 |
| FG Agents | 3 | R03, R04 |
| FG Enterprise | 4 | R05, R06 |
| FG Background | 1 | P06, I09 |

## hover

| Area | Rows | Tested by |
|---|---|---|
| IPC | 4 | N01, N02 |
| Ops | 15 | N01, N02 |
| Chat | 2 | N03 |
| Models | 1 | F12, F13, Q02 |
| Window | 6 | N17, N03 |
| Console | 1 | N03 |
| Shell | 4 | N17, N03 |
| UI keys | 1 | N03 |
| Theme | 1 | B01, B03 |
| CLI | 1 | R07, N01 |
| Providers | 4 | F12, F13, Q02 |
| Accounts | 1 | F12, F13, Q02 |
| Voice | 11 | M05, M11 |
| Voice tools | 1 | M05, M11 |
| Routing | 3 | N03 |
| Agent | 1 | N04 to N06 |
| Desktop | 12 | N04 to N06 |
| Web | 3 | N12 |
| Research | 2 | N12 |
| Studio | 2 | N12 |
| Code | 1 | N12 |
| Workspace | 1 | N12 |
| Safety | 9 | N07 to N09, N15 |
| Guard ext | 2 | N14 |
| Bridge | 4 | N15, A09 |
| Phone | 2 | N16 |
| Memory | 2 | N12 |
| Learning | 1 | N13 |
| History | 1 | N01, Q06 |
| Trace | 1 | N01, N02 |
| Settings | 3 | Q01 |
| Secrets | 3 | A11 |
| Profile | 1 | N01, N02 |
| Platform | 1 | N01, N02 |

## metis

| Area | Rows | Tested by |
|---|---|---|
| Chord | 10 | L03 |
| Dictation | 17 | L |
| Voice actions | 8 | N04, N09, N11 |
| Commands | 1 | N04, N09, N11 |
| Wake | 1 | N10 |
| Listen | 5 | M01 to M04 |
| Engines | 8 | L01, L16 |
| VAD | 4 | L02 |
| Audio | 1 | M01 to M04 |
| Latency | 2 | L05 |
| Language | 1 | L01, L16 |
| Vocabulary | 1 | L10 |
| Speakers | 3 | M01 to M04 |
| Accuracy | 1 | L01, L16 |
| Translation | 1 | L21 |
| Ask | 7 | M05, M06 |
| Suggest | 4 | M13 |
| Coach | 1 | M13 |
| Fact-check | 1 | M07 |
| Quick actions | 1 | N04, N09, N11 |
| Screen | 2 | K05, M14 |
| Privacy | 1 | M14, A05 |
| Indicator | 1 | M01 to M04 |
| Consent | 1 | M01 to M04 |
| Meetings | 4 | M08, K07 |
| At rest | 1 | L15, A06 |
| Brain | 5 | J07, J12 |
| Memory | 1 | J07, J12 |
| Memos | 1 | K04 |
