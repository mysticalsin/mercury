# Second repair wave: what people found while using Mercury

Testers used the finished Mercury for hours, area by area, the way its owner would (a manager in consulting: full days of meetings, many customers, no patience for software that looks finished but is not). They found real faults. You repair one part of them.

`S=$SCRATCH`

Read `$S/lanes/BRIEF-2.md` first, completely: the rules, the commands, how to finish. They all hold here.

## The faults

Your task names faults like `meetings 4`. That is the 4th entry of `findings` in the first block of `$S/use/found/meetings.md` (JSON: `title`, `severity`, `steps`, `expected`, `seen`, `picture`, `where`, `repair`). Open the picture when words are not enough. For meetings, brain, mind, agents and today the same file has a second block `## cause`: a second agent repeated each fault, and where the two differ the second one is right (`verdict`, `cause`, `repair`, `test`, `alsoSeen`). "not a fault" means: leave it, unless your task decides something else. The tester used a program of the commit `fe29200`; the code has moved since, so lines can be a little off. Paths like `$S/use/src/...` mean the same file in your worktree.

For each fault, in the order of what costs the person most:

1. See it in the code. If it does not hold (any more), write that down with the proof and go on.
2. Look for the same cause in other places, and for the one place where a repair closes them all.
3. Write a test that does what the person did, and see it fail. For things only a real browser shows (focus, layout, a form that is cancelled), say how you saw it, and look at it in the real program (below); a fault of looks needs no test of its own.
4. The smallest change that repairs the cause. The proposal of the tester is a hint, not an order.
5. See the test pass.

A repair must not take away anything a person can do today. What a page says stays true: change its words when the behavior changes. American spelling in everything a person reads. Every refusal is a plain sentence that says what to do. One word for one thing; no internal names, addresses, ids or typewriter letters for normal words. Nothing with `—`.

## Trying it for real

- Program: `$S/lane.sh <w> cargo build --offline -p local-brain-server --bin local-brain`, then copy `target/build/<w>/debug/local-brain` to a NEW name `$S/programs/local-brain-<lane>-<n>` (never over a file that runs: macOS stops that program).
- Interface: `cd <worktree>/apps/desktop && node_modules/.bin/vite build --outDir $S/dist-<lane> --emptyOutDir`.
- Your own copy of Mercury with a browser window: `UI=$S/dist-<lane> $S/use/start.sh <lane> <port> $S/programs/local-brain-<lane>-<n>` (fresh and empty; run again = restart with the same data; `$S/use/end.sh <lane>` stops it). Use it with `node $S/hand.mjs $S/use/<lane> <step> …`; the first 12 lines of that file explain the steps, `$S/use/BRIEF.md` the rest (pretend model, rules for your copy, what never to touch).

## At the end

The complete test programs of the crates you changed, Clippy for them with `--all-targets -- -D warnings`, `$S/ui.sh <w>` (all interface tests and the real build), `$S/lane-tauri.sh <w> cargo test --offline -j 4` only when you changed `apps/desktop/src-tauri` or `crates/guard`. Then commit in logical steps, and stop your copies. Other agents repair other parts at the same time: keep changes in shared files to the lines you need.
