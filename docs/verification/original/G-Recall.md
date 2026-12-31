# G-Recall · Brief 03

**UNTESTED** in the real app. Cargo was unavailable and the one permitted Rust installer attempt exited 1 with “Unable to run interactively.” The server binary was absent, so no browser session started or screenshots were taken. The shared harness was absent on this base.

Combined Recall filters and weights, note exclusion and live briefs. Briefs use current matches and do not save an answer.

Base commit `a149274fb7d54545fb4cdf04d6bcb8f50e3dad9f` on `cursor/mercury-original-03-recall-and-briefs`. Changes supplied as an uncommitted patch because Rust verification could not run. Artifact paths are relative to the delivered evidence archive root.

- `node scripts/journey/journeys/03-recall.cjs` exited 127. Artifact in `brief03-evidence/a149274fb7d54545fb4cdf04d6bcb8f50e3dad9f/03-recall/transcript.txt`.
- `node scripts/journey/journeys/03-briefs.cjs` exited 127. Artifact in `brief03-evidence/a149274fb7d54545fb4cdf04d6bcb8f50e3dad9f/03-briefs/transcript.txt`.

Supporting desktop checks passed. The command `pnpm --dir apps/desktop exec vitest run src/test/mercury.test.tsx src/test/field_guide.test.tsx src/test/codex_review_fixes.test.tsx` exited 0 with 97 passing tests. See `brief03-evidence/a149274fb7d54545fb4cdf04d6bcb8f50e3dad9f/commands.txt` and `vitest.log`. These checks do not establish real-app acceptance.
