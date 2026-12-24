# Test tools

Tools for trying Mercury. Python 3 standard library only, loopback only. Not part of the product.
Run from the repository root. Use a test vault: the folder name must contain `Test`.

## mcp_probe.py: Mercury as a server (LIVE-TEST-PLAN C1, C2)

In Mercury, open the test vault, connect an assistant under Settings > Connections and copy its token.
Then read the token without leaving it in the shell history:

    read -rs MERCURY_MCP_TOKEN; export MERCURY_MCP_TOKEN
    V="$HOME/Mercury Test Vault"

For the locked note check, make a note titled `Quiet cove` with the body
`Hidden phrase amber lantern. The word is quinceplum.` and lock it in Mercury.

    L=(--locked-title "Quiet cove" --locked-text "amber lantern" --locked-secret quinceplum)

Program mode (options come before `--stdio`):

    python3 _relay/tools/mcp_probe.py "${L[@]}" --stdio /Applications/Mercury.app/Contents/MacOS/mercury-desktop mcp --vault "$V"

HTTP mode (use the address Mercury shows for the connection):

    python3 _relay/tools/mcp_probe.py "${L[@]}" --http http://127.0.0.1:PORT/mcp --vault "$V"

- `--expect append` (default, append only on), `--expect read` (read token), `--expect full`
  (full token with append only off), `--expect revoked` (after removing the assistant).
- Without a locked note add `--skip-locked`. Without it that line is a FAIL.
- `run_orb` needs one automation in the vault, else it is a SKIP.
- Each run adds a few `Probe ...` notes, a task, a saved page and perhaps an automation run.
- Before writing, the probe drops a marker file in `Notes/` to prove the server serves that folder, then removes it.
- Over HTTP, `HTTP 413` for the 4 MB input is the expected refusal.
- Exit 1 on any FAIL. SKIP lines were not checked.

## mcp_test_server.py: Mercury as a client (C3, C4)

    export MCP_TEST_TOKEN=invented-test-token-01
    python3 _relay/tools/mcp_test_server.py --port 8765 --token-env MCP_TEST_TOKEN --log "$TMPDIR/mcp.log"

Add `http://127.0.0.1:8765/mcp` in Mercury with that invented token. Other uses:

    # redirect: the token must not reach the other port (no "redirect-target" line in the log)
    python3 _relay/tools/mcp_test_server.py --port 8766 --redirect --log "$TMPDIR/mcp-redirect.log"
    # as a local program (give Mercury the absolute path)
    /usr/bin/python3 /ABSOLUTE/PATH/mcp_test_server.py --stdio --log /ABSOLUTE/PATH/mcp-stdio.log
    # slow start
    python3 _relay/tools/mcp_test_server.py --port 8765 --start-delay 30
    # tools not marked read only, so Mercury should ask before a call
    python3 _relay/tools/mcp_test_server.py --port 8765 --mark-writes

Crew local tools take no sign-in: start the server without `--token-env`, and start the workspace with
`local-brain crew --tool-url http://127.0.0.1:8765/mcp`.

Tools: `echo`, `add`, `slow` (`seconds`; Mercury gives up at 20 s), `fail`, `long_text` (`length`), `injection`.
The log records whether an Authorization header arrived and the first 12 characters of the token's SHA-256,
never the value. Compare with `printf %s "$MCP_TEST_TOKEN" | shasum -a 256`.
Disconnect and reconnect: stop the server with Ctrl+C and start it again.

## scripted_model.py: agents without a real model

    python3 _relay/tools/scripted_model.py

Pretends to be LM Studio on `127.0.0.1:1234`; Mercury finds it by itself as `LM Studio · scripted-test`. A message says what
it does: `wait 30` writes a word a second, `call save_page {"name":"A","text":"B"} then ask_user {"question":"C?"}` calls
tools one after the other, `tools` names the tools it was offered, anything else is repeated. Every request is kept in
`scripted-requests.jsonl` beside the file (not tracked), so a test can read what left Mercury.

## client.py: the calls of the page, from Python

`Mercury(port, token)` signs in with the start link's token. `ws()` reads the workspace, `act("job.send", {"thread": id,
"prompt": "tools"})` runs an action, `wait(job)` waits for a run.
