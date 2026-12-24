# shipping

## 1. deploy/fly.sh silently mints and installs a brand-new MERCURY_SECRET_KEY whenever `fly secrets list` merely fails or errors, even on a server that already has one and already has sealed data under the old key.

Verdict: partly, severity low

Who: Not an attacker from the nine groups — this is an operator/self-inflicted availability bug triggered by a transient failure of the `fly` CLI (network blip, re-auth, rate limit) on a redeploy of an already-running Fly server. It fits the review's 'updates and going back to an older version' and 'where are the secret key and backup key made' areas.

Proof: On my box I replaced `fly` with a stand-in script in PATH whose `secrets list` subcommand exits non-zero (simulating a CLI/API hiccup) and whose `secrets import --stage` subcommand just logs what it received. Running `deploy/fly.sh` unmodified against that stand-in (answers `acme` / blank region) produced: `fly secrets list --app acme` (exit 1) then, because `set -eu` has no `pipefail` and the whole pipeline's exit status is grep's, not `fly`'s, the `||` branch still fired: `fly secrets import --app acme --stage` ran and received a brand-new `MERCURY_SECRET_KEY=<32 random hex bytes>` on stdin — overwriting whatever key the app already had. Separately, on my real `local-brain` box I confirmed what that overwrite does to a running server: after making a backup and fetching the one-time backup key under secret A, restarting the exact same --data folder under a different 32+-char secret B makes `/api/admin/backup/key` and `/api/admin/backup` fail with 'The backup key cannot be opened with this MERCURY_SECRET_KEY', i.e. every backup made under the old key becomes unusable and no new one can be made until the old key is found.

Where: deploy/fly.sh lines 16-17: `fly secrets list --app "$app" | grep -q MERCURY_SECRET_KEY || printf 'MERCURY_SECRET_KEY=%s\n' "$(openssl rand -hex 32)" | fly secrets import --app "$app" --stage`

Harm: On a Fly-hosted server that already has an owner, people and model-provider keys sealed with its current MERCURY_SECRET_KEY, a routine re-run of fly.sh (the documented way to ship 'a new version', per other-hosts.md) can replace that key the moment `fly secrets list` has any hiccup. After the next deploy picks up the new secret, the server starts normally (it doesn't know its own data is now unrecoverable), but every existing backup becomes permanently unreadable, the backup key can no longer be shown or rotated, nightly backups start failing silently (surfaced only as a 'problem' string on the admin status page, which nobody is told to watch right after a routine update), and all previously saved model-provider/connected-app secrets are orphaned. This directly undercuts S10/S13's core promise that a backup can always bring a server back.

Repair (first agent): Make the existing-secret check unambiguous and fail loudly on any CLI error instead of silently treating 'the command failed' the same as 'the secret is absent': e.g. capture `fly secrets list --app "$app"`'s own exit code with `set -o pipefail` (or into a variable) and `exit 1` with a clear message if the list call itself failed, only generating/importing a new key when the call succeeded and definitively did not list MERCURY_SECRET_KEY. The test that would have caught this: run fly.sh (or the equivalent idempotency check extracted into a testable shell function) against a stub `fly` whose `secrets list` exits non-zero, and assert that no `secrets import` happens and the script aborts.

Second agent: THE SCRIPT DEFECT IS REAL. I ran the frozen deploy/fly.sh with a stand-in `fly` (env -i, PATH holding only the stand-in and /usr/bin:/bin). With `secrets list` exiting 1, the script ran `fly secrets import --app acme --stage` (84 bytes, a new key on stdin), then `fly deploy`, and exited 0. With the list working and the key present there was no import. The trigger is narrow: `fly status`, `volumes list`, `secrets import` and `deploy` around it must still succeed.

THE STATED HARM IS MOSTLY WRONG. On my own box I saved a model key, made a backup, took the backup key, and restarted the same data folder under another MERCURY_SECRET_KEY:
- Sign-in with the old password: 200.
- 'backup now': 500, 'The backup key cannot be opened with this MERCURY_SECRET_KEY'. The status page shows the same sentence.
- 'Make a new key' (again:true): 200. The next backup and check succeeded (checked_ok true). So the key CAN be rotated.
- The OLD backup, restored with the OLD backup key on an empty server running the NEW secret: restore 200, sign-in 200, the saved OpenAI key present with the same tail. Backups do not become unreadable, and keys are not lost if the owner kept the backup key, as the guide tells them to.

What is really lost: the live server's sealed keys and app connections (re-enter them, or restore), and backups stop until the owner presses 'Make a new key'. Older backups are lost only if the owner never took the backup key.

THE PROPOSED REPAIR DOES NOT WORK. With `set -o pipefail` added, the same failing list still ran the import: the failed pipeline still takes the `||` branch. `pipefail` also is not dependable under `#!/bin/sh`, and with `grep -q` it can fail a good list through SIGPIPE.

(Harness note: the sandbox made box.py's stop fail silently across commands, so I stopped my own first server, matched by port and data folder, with one unsandboxed kill.)

Repair (second agent): Ask first and then look, so that `set -e` stops on a failed call:
secrets=$(fly secrets list --app "$app")
printf '%s\n' "$secrets" | grep -q MERCURY_SECRET_KEY || ...
Do the same for `volumes list`. I ran this version: a failing list exits 1 with no import and no deploy, an empty list imports, and a list with the key does not. Test: run fly.sh with a stub `fly` whose `secrets list` exits non-zero and assert there is no `secrets import`. The present test (tests/hosting.rs) only checks that the text is in the file. deploy/fly.sh:16-17. The same pattern is at lines 13-14: a failed `fly volumes list` ran `fly volumes create ... --size 10 --yes` in my test, which makes a second billed volume.

## 2. The per-address brute-force throttle for sign-in relies entirely on a hosting platform correctly stripping and overwriting one named header (`--visitor-header` / `MERCURY_VISITOR_HEADER`, e.g. `cf-connecting-ip` on Render, `fly-client-ip` on Fly), with no check in the server itself that the value actually came from the platform's own edge rather than straight from the caller.

Verdict: refuted, severity note

Who: Group 1 (an outsider with no account) once a visitor-header is configured — which is exactly what docs/hosting tells every host operator to do, and what render.yaml and fly.toml ship as the default.

Proof: On my box I started `local-brain server` with `--visitor-header cf-connecting-ip` over https (matching render.yaml's own setting) and sent sign-in attempts directly to it, each carrying a different, self-chosen `cf-connecting-ip` value, exactly as render.yaml's own comment assumes only Render's edge could do: 20 wrong-password tries with 20 different claimed source addresses all returned 401 with no 429 anywhere (`{401: 20}`), and Ben's correct password then succeeded immediately on the first try with a fresh claimed address — i.e. the per-source and per-(account,source) wait counters (FREE_PER_SOURCE=10, FREE_PER_ACCOUNT=3) never engage because the code trusts whatever value arrives in that header verbatim. By contrast, with no visitor-header configured at all, the same test (no header sent) correctly throttles after 3 tries (401,401,401,429,429) and the real password attempt is throttled too, which is the intended fallback.

Where: crates/local-brain-server/src/door/checks.rs `Inner::source()` (around line 123-133): `self.options.visitor_header.as_ref().and_then(|name| headers.get_all(name)...)` is taken as the caller's real address with no verification that the request's TCP peer is in fact the configured proxy (e.g. loopback/private, or an allow-listed edge range) before trusting that header; `deploy/render.yaml` and `deploy/fly.toml` both set this exact kind of header by default.

Harm: If a Mercury server's HTTP port is reachable by anything other than the one trusted proxy hop the operator has in mind — which I could not rule out for Render/Fly's actual edge topology from this offline sandbox (see notChecked) — an outsider can present an arbitrary distinct fabricated address on every request and fully defeat the growing-wait brute-force protection described in SERVER.md ('Somebody guesses passwords | Long passwords, growing waits...'), falling back only to the much weaker FREE_PER_ACCOUNT_ANYWHERE=1000/day ceiling, i.e. turning '3 free tries, then exponential backoff' into 'about 1000 tries a day' against any known email address.

Repair (first agent): Don't trust a configured header purely because a flag names it; only honor it when the immediate TCP peer is a configured/known proxy address (e.g. restrict to loopback for a sidecar reverse proxy as the Mac's own `serve` command already does for its own host check), or require the proxy to sign/attest the value. At minimum, docs/hosting should tell the operator how to verify, for their specific host, that the named header cannot be set by the public internet (not just that 'the front door writes it'), since this is the single control point the whole growing-wait design rests on. Test: a request sent directly to the bound port with a forged value of the configured header must be refused or ignored by the throttle, not accepted as the real source.

Second agent: The code does trust the configured header (checks.rs:123-133), but the reproduction has no proxy in front, a layout that none of the three host files produces. I ran an https-configured box with `--visitor-header cf-connecting-ip`:
- Forged values sent straight to the port: 401 eight times (the report's result).
- The same forged values through a small front door of my own that overwrites the header, as a host does: 401, 401, 401, then 429.

In the deployed layouts, compose publishes only Caddy's ports 80 and 443, never 8080. Render and Fly reach the port through their own front door.

It is also a written decision: SERVER.md:112 ('believed only when a proxy is configured') and S9 at SERVER.md:214 ('each file for a host says which header carries the visitor's address, and only what that host adds is believed'). The last-entry rule against visitor-written prefixes is tested in tests/door/checks.rs.

The one thing I cannot check offline is that Render's and Fly's edges really replace cf-connecting-ip and fly-client-ip, as render.yaml and fly.toml say. docs/hosting/README.md says no host has been tried yet. If a header were not replaced, the report's effect would follow, limited by the 1000-a-day account count.

Repair (second agent): No code change for this. The proposed 'only trust a loopback peer' would break all three hosts, because the peer is the Caddy container or the host's internal proxy, never loopback. Every visitor would then fall back to the per-account count, where 3 wrong tries by a stranger lock out the real person. Worth doing: on the first real deploy, send a forged header from outside and check that the wait still starts. The real weakness in this function is IPv6 (see alsoFound). crates/local-brain-server/src/door/checks.rs:123-133

## 3. Cargo.lock carries two different major/minor versions of several internet-facing or parsing crates at once (reqwest 0.12.28 and 0.13.5; tokio-tungstenite/tungstenite 0.26.2 and 0.29.0; quick-xml 0.41.0 and 0.42.0; nom 7.1.3 and 8.0.0; miniz_oxide 0.8.9 and 0.9.1; webpki-roots 0.26.11 and 1.0.12).

Verdict: partly, severity note

Who: Not directly exploitable by any of the nine groups by itself; this is a hardening/maintenance finding for the S13 'independent security review... with every finding closed' and dependency-audit requirement.

Proof: Read directly from Cargo.lock (see the version inventory in 'looked'); no live exploit attempted, since this is a static fact about the lockfile, not a behaviour to reproduce on a box.

Where: Cargo.lock (root of the workspace)

Harm: A future advisory that only gets backported to one of the two coexisting majors (common, since maintainers often patch only the latest line) can leave the workspace vulnerable through the older pulled-in copy even after `cargo update` appears to have run, and it doubles the code that has to be read in any future security review of the HTTP/XML/TLS surface.

Repair (first agent): Run `cargo tree -d` (or `cargo deny check bans`) to find which workspace crates pull the older line of each pair, and bump or pin them to converge on one version per crate; add a CI check (alongside the existing licences/outbound checks in ci.yml) that fails when `cargo tree -d` reports duplicate majors for a chosen allow-list of security-relevant crates.

Second agent: The versions are in Cargo.lock, but I walked the lock graph from local-brain-server without the `desk` feature, as the Dockerfile builds it, and the server has one copy of almost all of them:
- reqwest 0.13.5 comes only from tauri, through hover-core (Mac desk).
- tungstenite 0.26 comes only from hover-core.
- quick-xml 0.41 comes from wayland-scanner, and nom 7 from cexpr (both build-time or desktop).
- webpki-roots 0.26.11 is a shim that depends on 1.0.12 and is not in the server.
- Only miniz_oxide is really doubled (0.8.9 under png, 0.9.1 under flate2).
No weakness is shown for any of them.

Libraries in the server that read outside data: hyper 1.13.1, h2 0.4.21, axum 0.8.9, tower-http 0.6.11, tungstenite 0.29.0, reqwest 0.12.28, rustls 0.23.49, rustls-webpki 0.103.17, ring 0.17.14, url 2.5.9, rusqlite 0.37.0 with bundled SQLite 3.50.2, zip 2.6.1, flate2 1.1.11, lopdf 0.42.0, pdf-extract 0.12.1, image 0.25.10, png 0.18.1, zune-jpeg 0.5.17, quick-xml 0.42.0. Interface: react and react-dom 19.3.1, lucide-react 0.511.0 (vite 6.4.6 is build only). Apart from SQLite (see alsoFound), I know of no published weakness that affects these versions. Advisories newer than my knowledge cannot be checked offline.

Repair (second agent): Do not fail CI on duplicate versions: they come from third-party trees (tauri, wayland, bindgen) that this workspace cannot converge. Add `cargo audit` (or `cargo deny check advisories`) for both Cargo.lock files, and `pnpm audit --prod` for the interface, to ci.yml. Cargo.lock. The real gap is .github/workflows/ci.yml: it checks licences and outside addresses but runs no advisory check.

## Also: The sign-in wait counts each full IPv6 address as its own visitor, so one machine with an ordinary /64 never meets the per-address limits.

Severity low, shown: True

Who: 1 (an outsider with no account), with one machine that has an IPv6 /64, against a host whose front door accepts IPv6 and is set up correctly.

Proof: On my box with `--visitor-header` set, I sent the header values a front door would write for one /64 (2001:db8:1:2::1 to ::c):
- 12 wrong tries on one account: all 401.
- 12 different accounts from the same /64: all 401.
Controls: one IPv4 address got 429 after 3 tries on one account, and after 10 tries across accounts.

The addresses were header values; I did not bind real IPv6 addresses. In the code, source() passes the whole IpAddr on as text (checks.rs:127-132), and turns() hashes it (sign_in.rs:197). Whether each host accepts IPv6 cannot be checked offline.

Where: crates/local-brain-server/src/door/checks.rs:127-132

Harm: The per-source limit (10) that slows password spraying, and the per-account-and-source limit (3), do nothing. Only the 1000-per-account count is left, about 1000 or more guesses a day per account. Passwords are at least 12 characters, so the harm is limited.

Repair: In Inner::source, turn an IPv4-mapped IPv6 address into its IPv4 form, and cut any other IPv6 address to its first 64 bits before it becomes the source. Test in tests/door/checks.rs: tries from several addresses of one /64 share one wait.

## Also: The Fly guide has the operator put the secret key on the command line, after the step where they have already signed in, while saying to do it before anybody signs in.

Severity low, shown: False

Who: Not an attacker: the operator following docs/hosting/other-hosts.md in order. The key then also sits in shell history and, while the command runs, in the list of running programs of their computer.

Proof: By reading:
- other-hosts.md:10-11: step 2 runs fly.sh, step 3 opens the owner link.
- Line 13, after those steps: `fly secrets set MERCURY_SECRET_KEY=... --app NAME` 'before anybody has signed in'.
- fly.sh:15 takes care to pass the key on standard input so that it 'appears in no list of running programs'; the guide's command does the opposite.
- The first backup, and so the sealed backup key, is made at the first clock tick (20 s) after an account exists (door/clock.rs, keep/server.rs:478-489).
On my box, changing the secret after that made every backup fail until 'Make a new key' was pressed. I did not run the real fly commands.

Where: docs/hosting/other-hosts.md:10-13

Harm: A copy of the server's secret key in shell history. An operator who does it after step 3 gets a server whose backups fail and whose saved keys no longer open.

Repair: Let fly.sh own the choice: before importing, accept a pasted key (read without echo) or make one and show it once on the terminal for the password manager, and keep handing it to `fly secrets import` on standard input. Remove the `fly secrets set MERCURY_SECRET_KEY=...` sentence.

## Also: The bundled SQLite (3.50.2) predates the fix for SQLite's published WAL-reset bug, which can corrupt a database in rare cases.

Severity low, shown: False

Who: No attacker needed: two connections on the same database writing or checkpointing at the same instant (the server, and possibly a console command beside it).

Proof: libsqlite3-sys 0.35.0 in Cargo.lock; its sqlite3.h says 3.50.2, and the server program carries the 3.50.2 source id. Cargo.toml:53 uses the `bundled` feature, and crew-core/src/store.rs:236 sets WAL. That 3.7.0 to 3.51.2 are affected, fixed in 3.51.3 and backported to 3.50.7, is from my own knowledge and could not be checked offline. I did not reproduce any corruption.

Where: Cargo.toml:53 (rusqlite 0.37) and Cargo.lock (libsqlite3-sys 0.35.0)

Harm: A rare corruption of the one database that holds everybody's things; the fallback is the last nightly backup.

Repair: Move rusqlite and libsqlite3-sys to a release that bundles SQLite 3.51.3 or later, after checking the advisory on sqlite.org. An advisory check in CI helps only if it lists this; a test that asserts a lowest `rusqlite::version()` would keep it from going back.

## Also: On a machine of your own, the guide's command writes deploy/.env with the secret key readable by every local account.

Severity note, shown: True

Who: Another account on the operator's machine, or 9 (somebody with that disk or a copy of it), since the key lies on the same disk as the data.

Proof: I ran the same kind of `printf ... > file` with the usual umask 022 in my box folder: the file is -rw-r--r--. compose.yaml:3 and other-hosts.md:25 set no umask and no chmod. .gitignore and .dockerignore do keep .env out of the repository and the image. The SERVER.md:151 sentence 'The key for secrets is not on the disk' does not hold for this way of hosting.

Where: deploy/compose.yaml:3 and docs/hosting/other-hosts.md:25

Harm: The key that opens the saved model keys and app connections can be read by other local users and travels with any copy of the disk.

Repair: Write `(umask 077; printf ... > .env)` in both places, and say in the guide that on your own machine the key is on the same disk as the data.
