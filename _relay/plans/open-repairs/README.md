# Open repairs

Everything that was found while Mercury was attacked (security review, 17 areas) and used by hand (15 areas), and what was decided about it. This folder is the work list; it goes away when all of it is joined, and `_relay/evidence/` keeps the result.

- `security/<area>.md`: each finding with the verdict of a second agent who tried to refute it. Where the two differ, the second one is right.
- `use/<area>.md`: each fault a tester saw twice, with steps, picture names, cause and smallest repair. A block `## cause` comes from a second agent who repeated it; where they differ, it is right.
- `lanes/<lane>.md`: the exact task of each repair job, with the decisions already taken. One lane = one branch `tony/<lane>` = one worktree under `target/swarm/`.
- `BRIEF-security.md`, `BRIEF-use.md`, `BRIEF-repairs.md`: how a reviewer, a tester and a builder works here. `$SCRATCH` stands for the lead's temporary folder; its tools that matter are tracked in `_relay/tools/`.

## State (24 December 2026, 15:13 Toronto)

| Lane | What | State |
| --- | --- | --- |
| s-people | limits, membership, invitations, links on a server | joined |
| s-keep | restore, backups, deleted accounts | built, attacked, being settled |
| s-keys | size limits of requests, keys for AI tools, room keys | built, being attacked |
| s-trust | marks for words from outside, sign-in locks, a hostile server | built, being attacked |
| s-read | foreign PDF and Office files read in a process of their own | being built |
| s-out | what leaves the Mac for a company's server | being built |
| u-files, u-notes, u-today | what agents make; notes; Today, tasks, schedules | being built |
| u-settings, u-first, u-meetings, u-mind | settings; the first hour; meetings; Ask and the graph | being built |
| s-disk | a full disk on a server | waits for s-keep, s-keys |
| s-words | words of colleagues and runs a model wrote | waits for s-trust |
| s-step | notes in step, sleeping runs | waits for s-trust, s-keys |
| u-brain, u-chat, u-rooms | the Brain; chats; rooms and the board | wait for s-trust |
| u-tools | Mercury and other programs | waits for s-keys |
| u-company | a Mac and its company's server, two people on one server | waits for s-out, s-step |
| u-guide | the hosting guide | waits for s-disk |

The security findings of the first round (areas getting-in, keeping, every-address, network, ai-keys, roles, people-apart, agents, mac-client) belong to s-people, s-keep, s-keys and s-trust; browser and shipping are repaired in `48ee5b8`; the finding in `apps.md` did not hold.

**Do not open a server to other people before s-read and s-disk are joined:** a prepared PDF can stop the server (`security/hostile-uploads.md`).
