# Mercury journeys

## Launch

From the repository root on Linux, run any of these commands.

```sh
scripts/journey/run.sh
scripts/journey/run.sh M-Notes M-Tasks
scripts/journey/run.sh P-A
```

The runner discovers the files in `scripts/journey/journeys/` in name order. It rejects unknown names before launching anything. Each journey gets a new home, vault, state folder, Hover storage and browser profile. Mercury listens on a free loopback port. The six initial journeys run against the built UI and the default `local-brain serve` binary.

The first run builds missing outputs, installs the frozen desktop and driver dependencies as needed, and uses system Chromium or installs Playwright's Chromium. Set `JOURNEY_CHROMIUM` to an executable path to choose a browser. The runner reuses existing builds. After changing product code or switching revisions, run `JOURNEY_REBUILD=1 scripts/journey/run.sh` to rebuild.

## Doctor

```sh
scripts/journey/run.sh --doctor
```

Check the commit, available journeys, executables and existing builds. Use Node 22 or newer, pnpm, stable Rust, a C/C++ toolchain, CMake and libclang. For a headed browser install Xvfb, xvfb-run and xauth. Without those three the browser runs headless and the transcript records that choice. The Playwright dependency lives here, outside the desktop package.

Native journeys require Linux, the Tauri prerequisites from the desktop-app job in `.github/workflows/ci.yml`, Xvfb with xauth, D-Bus, Openbox, wmctrl, xdotool and ImageMagick's `import`. A native journey cannot fall back to Chromium.

## Drive

The seed uses the new server's own launch credential for fixture setup only. It creates a workspace if necessary, writes two linked Kestrel notes, a dated meeting and transcript, and tasks in To do, In progress and Done. It locks another note with a random, discarded passphrase and checks for ciphertext on disk. The fixture text is fixed. Mercury chooses identifiers, timestamps and encryption randomness. The import destination starts with an empty Notes directory so Mercury never creates a Welcome note there.

A browser journey receives a Playwright `page` signed in via Mercury's normal launch redirect. Use `await open('notes')` to visit a Mind route, act through visible controls, then `await reload()` and verify both the rendered result and the files under `vault`. Use `log(text)`, `await shot('short-label')` and `await until(description, asyncCheck)` for evidence and bounded polling. The context includes `home`, `seed` and the loopback `origin` without credentials. For a round trip, `await emptyVault()` starts an independent server and browser context with its own helpers.

## Evidence

Each invocation creates a distinct directory under `evidence/journey/<full-HEAD>/<journey>/` containing `transcript.txt`, `seed.json`, numbered PNGs and `result.json`. The journey directory also holds the latest result, whose `artifact` points to the exact run. Archive that run with the proof. Evidence is ignored by Git. The commit identifies the product checkout. When testing an uncommitted harness, supply its diff with the evidence.

On pull requests, pushes to main and calls to the CI workflow, **Real-app journeys** runs the full suite under Xvfb. Download `journeys-<commit>` from the Actions run for the contents of `evidence/journey/`, including evidence from failed journeys.

| Status | Exit | Meaning |
| --- | ---: | --- |
| PASS | 0 | All journey assertions completed. |
| FAIL | 1 | A journey step or assertion failed. Inspect the transcript and failure screenshots. |
| UNTESTED | 2 | Setup failed before the journey could run. A screenshot may be unavailable. |

All selected journeys run even if one fails. A failure takes precedence over an untested result. A usage error returns 2. Never treat a missing run as a pass.

## Cleanup

The runner records PIDs and closes Playwright and its own child processes. The virtual display and native bus belong to the individual worker. When available, Tini also reaps orphaned child processes in containers. Interrupt with Ctrl-C. A worker that runs for more than three minutes is stopped. The supervisor removes the temporary home, including any downloaded ZIP and both vaults, and leaves the evidence in place. No process is selected by name. Do not log tokens, cookies, passphrases or private data.

## Add a journey file

Create `scripts/journey/journeys/<row>.mjs` using letters, digits, underscores or dashes. Export one async function. Keep side effects inside the function. See [M-Notes](journeys/M-Notes.mjs) for the full create, edit and reload flow.

```js
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

export default async function ({ open, page, reload, seed, vault, shot }) {
  const note = seed.notes[0]
  await open('notes')
  const select = () => page.getByLabel('Notes list').getByText(note.title, { exact: true }).click()
  await select()
  await reload()
  await select()
  assert.equal((await page.getByLabel('Note text', { exact: true }).inputValue()).trim(), note.body)
  assert.ok((await readFile(join(vault, note.path), 'utf8')).includes(note.body))
  await shot('reopened')
}
```

CommonJS browser journeys can use `<row>.cjs` with `module.exports = async function (ctx) { ... }`. Both formats receive the same context. To adapt a standalone script, move its actions into the exported function, use the supplied page and vault, and throw on failure. Keep any CLI entry point behind `if (require.main === module)`. Calling `process.exit()` skips evidence collection. Run by name without the extension. Each name must be unique across both formats.

For a native file use `.mjs` and also export `const native = true`. The runner stops the seeding server, opens the real Tauri binary with that vault and its own packaged UI, and activates the Mercury window. Use `window` (X11 ID), `x(...args)` (xdotool), `shot`, `log`, `until`, `home`, `seed` and `vault`. For example, `x('key', '--clearmodifiers', 'ctrl+r')` sends a keystroke to the active window.

Run the journey alone and with the suite. Add only your row to `docs/verification/original/<row>.md` following [M-Notes](../../docs/verification/original/M-Notes.md). Copy the command, exit code, full commit, artifact path and status from the result. Describe any failure precisely and preserve the assertion. Regenerate the table with `node scripts/journey/index.mjs`. Leave `docs/rebuild/PARITY.md` and CI unchanged.
