#!/usr/bin/env python3
"""Acts as a client of Mercury's MCP server and checks answers and refusals. Test tool only.

It writes invented notes and tasks, so it only runs against a vault folder named like "...Test...".
The token is read from an environment variable (MERCURY_MCP_TOKEN) and never printed.
"""
import argparse
import http.client
import json
import os
import queue
import subprocess
import sys
import threading
import time
import urllib.parse
import uuid

HANDSHAKE = "2025-11-25"
CURRENT = "2026-07-28"
WAIT = 15
READ = ["brain_overview", "search_notes", "read_note", "ask_mind", "list_tasks", "list_meetings",
        "find_unlinked_mentions", "graph_explore", "proactive_insights", "list_skills", "list_orbs",
        "list_connectors", "genui_visualize"]
APPEND = ["write_note", "create_task", "run_orb"]
FULL = ["link_mention", "update_task_status"]
ACCESS_ERROR = -32000

results = {"PASS": 0, "FAIL": 0, "SKIP": 0}


def report(state, name, why=""):
    results[state] += 1
    print(f"{state} {name}" + (f": {why}" if why else ""), flush=True)


def check(name, ok, why=""):
    report("PASS" if ok else "FAIL", name, "" if ok else why)
    return ok


def brief(value):
    text = json.dumps(value) if not isinstance(value, str) else value
    return text[:200]


class Stopped(Exception):
    pass


class Stdio:
    def __init__(self, command, token):
        env = dict(os.environ, MERCURY_MCP_TOKEN=token)
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL, env=env)
        self.lines = queue.Queue()
        self.writes = queue.Queue()
        self.next = 0
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=self._write, daemon=True).start()

    def _read(self):
        for line in self.process.stdout:
            self.lines.put(line)
        self.lines.put(None)

    def _write(self):
        while True:
            data = self.writes.get()
            try:
                if data is None:
                    self.process.stdin.close()
                    return
                self.process.stdin.write(data)
                self.process.stdin.flush()
            except (OSError, ValueError):
                return

    def raw(self, data, wanted, wait=WAIT):
        """Sends one line and returns (status, answer to the id `wanted`)."""
        self.writes.put(data + b"\n")
        end = time.monotonic() + wait
        while True:
            try:
                line = self.lines.get(timeout=max(0, end - time.monotonic()))
            except queue.Empty:
                raise Stopped(f"no answer within {wait} s") from None
            if line is None:
                self.lines.put(None)
                raise Stopped("the program closed its output")
            try:
                message = json.loads(line)
            except ValueError:
                raise Stopped("a line on standard output is not JSON") from None
            if message.get("id") == wanted:
                return 200, message

    def request(self, method, params=None, wait=WAIT):
        self.next += 1
        message = {"jsonrpc": "2.0", "id": self.next, "method": method, "params": params or {}}
        return self.raw(json.dumps(message).encode(), self.next, wait)

    def notify(self, method):
        self.writes.put(json.dumps({"jsonrpc": "2.0", "method": method}).encode() + b"\n")

    def close(self):
        """True when the program left by itself after its input closed."""
        self.writes.put(None)
        try:
            self.process.wait(5)
            return True
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(5)
            return False


class Http:
    """One connection for each request. No proxy is used and no redirect is followed."""

    def __init__(self, url, token):
        self.url, self.token, self.next, self.version = urllib.parse.urlsplit(url), token, 0, None

    def raw(self, data, wanted=None, wait=WAIT, headers=None):
        all_headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        if self.token:
            all_headers["Authorization"] = f"Bearer {self.token}"
        if self.version:
            all_headers["MCP-Protocol-Version"] = self.version
        all_headers.update(headers or {})
        link = http.client.HTTPConnection(self.url.hostname, self.url.port, timeout=wait)
        try:
            try:
                link.request("POST", self.url.path or "/", data, all_headers)
            except (BrokenPipeError, ConnectionResetError):
                pass  # A server may refuse a large body before it has all arrived. Read why.
            response = link.getresponse()
            status, body = response.status, response.read()
        except (OSError, http.client.HTTPException) as error:
            raise Stopped(f"no answer: {type(error).__name__}: {error}") from None
        finally:
            link.close()
        try:
            return status, json.loads(body) if body else {}
        except ValueError:
            return status, {"notJson": body[:200].decode("utf-8", "replace")}

    def request(self, method, params=None, wait=WAIT):
        self.next += 1
        headers = None
        if params and "_meta" in params:
            headers = {"MCP-Protocol-Version": CURRENT, "Mcp-Method": method}
        message = {"jsonrpc": "2.0", "id": self.next, "method": method, "params": params or {}}
        return self.raw(json.dumps(message).encode(), self.next, wait, headers)

    def notify(self, method):
        self.raw(json.dumps({"jsonrpc": "2.0", "method": method}).encode())

    def close(self):
        return True


def error_code(answer):
    return (answer.get("error") or {}).get("code") if isinstance(answer, dict) else None


def tool(link, name, args):
    """(ok, structured result or refusal text, whole answer)."""
    _, answer = link.request("tools/call", {"name": name, "arguments": args})
    result = answer.get("result")
    if result is None:
        return False, brief(answer.get("error") or answer), answer
    if result.get("isError"):
        return False, result["content"][0]["text"], answer
    return True, result.get("structuredContent"), answer


def shows(name, link, args, fits, label=None):
    ok, value, _ = tool(link, name, args)
    good = False
    if ok:
        try:
            good = bool(fits(value))
        except (KeyError, TypeError, IndexError):
            good = False
    check(label or f"call {name}", good, brief(value))
    return value if good else None


def refused(label, link, name, args, words):
    ok, value, _ = tool(link, name, args)
    check(label, not ok and words in str(value), brief(value))


def resources(link):
    found, cursor = [], None
    for _ in range(50):
        _, answer = link.request("resources/list", {"cursor": cursor} if cursor else {})
        result = answer["result"]
        found += result["resources"]
        cursor = result.get("nextCursor")
        if not cursor:
            break
    return found


def serves_this_folder(link, vault):
    """Before anything is written through the server: a file put in the folder must show up."""
    name = f"mcp-probe-marker-{uuid.uuid4().hex[:12]}"
    folder = os.path.join(vault, "Notes")
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, name + ".md")
    with open(path, "x", encoding="utf-8") as out:
        out.write(f"# {name}\n\nPut here by mcp_probe to prove which folder is served.\n")
    try:
        return any(name in r["name"] or name in r["uri"] for r in resources(link))
    finally:
        os.remove(path)


def locked_checks(link, options, expect):
    title, text, secret = options.locked_title, options.locked_text, options.locked_secret
    if not (title and text and secret):
        report("SKIP" if options.skip_locked else "FAIL", "locked note never appears",
               "not checked: lock a note in Mercury and give --locked-title, --locked-text and --locked-secret")
        return
    leaks = []

    def look(label, answer, banned):
        body = json.dumps(answer, ensure_ascii=False).lower()
        leaks.extend(f"{label} shows the {what}" for what, value in banned if value.lower() in body)

    everything = [("secret word", secret), ("title", title), ("text", text)]
    # Calls that send nothing about the note: not even its title may come back.
    for name, args in [("brain_overview", {}), ("list_tasks", {}), ("list_meetings", {}),
                       ("find_unlinked_mentions", {}), ("graph_explore", {}), ("proactive_insights", {}),
                       ("list_skills", {}), ("list_orbs", {}), ("list_connectors", {})]:
        look(name, tool(link, name, args)[2], everything)
    look("resources/list", resources(link), everything)
    # Calls that send the title or the text: the server may repeat what was sent, but find nothing.
    for given in (title, text):
        for name, key in [("search_notes", "results"), ("ask_mind", "citations")]:
            ok, value, answer = tool(link, name, {"query": given})
            look(name, answer, [("secret word", secret)])
            if ok:
                look(f"{name} hits", value[key], everything)
        ok, value, answer = tool(link, "read_note", {"idOrTitle": given})
        if ok:
            leaks.append("read_note opened a note for the locked title or text")
        look("read_note", answer, [("secret word", secret)])
        look("genui_visualize", tool(link, "genui_visualize", {"prompt": given})[2], [("secret word", secret)])
        _, answer = link.request("resources/read", {"uri": "mercury://note/" + urllib.parse.quote(given)})
        if "result" in answer:
            leaks.append("resources/read answered for the locked title or text")
    check("locked note never appears", not leaks, "; ".join(sorted(set(leaks))[:6]))


def run(link, options, vault):
    expect = options.expect
    status, answer = link.request("initialize", {
        "protocolVersion": HANDSHAKE, "capabilities": {}, "clientInfo": {"name": "mcp-probe", "version": "1"}})
    if expect == "revoked":
        check("a revoked token cannot initialize", error_code(answer) == ACCESS_ERROR, f"{status} {brief(answer)}")
        status, answer = link.request("tools/call", {"name": "brain_overview", "arguments": {}})
        check("a revoked token cannot call a tool", error_code(answer) == ACCESS_ERROR, f"{status} {brief(answer)}")
        return
    info = (answer.get("result") or {}).get("serverInfo") or {}
    if not check("initialize", info.get("name") == "mercury" and answer["result"].get("protocolVersion") == HANDSHAKE,
                 f"{status} {brief(answer)}"):
        return
    if isinstance(link, Http):
        link.version = HANDSHAKE
    link.notify("notifications/initialized")
    _, answer = link.request("ping")
    check("ping", answer.get("result") == {}, brief(answer))
    version = link.version if isinstance(link, Http) else None
    _, answer = link.request("server/discover", {"_meta": {
        "io.modelcontextprotocol/protocolVersion": CURRENT, "io.modelcontextprotocol/clientCapabilities": {}}})
    if version:
        link.version = version
    check("server/discover (current revision)",
          CURRENT in (answer.get("result") or {}).get("supportedVersions", []), brief(answer))

    if not check("the server reads the Test folder given", serves_this_folder(link, vault),
                 "a marker file put in the folder did not appear; nothing was written through the server"):
        return

    _, answer = link.request("tools/list")
    listed = [t["name"] for t in (answer.get("result") or {}).get("tools", [])]
    wanted = READ + (APPEND if expect != "read" else []) + (FULL if expect == "full" else [])
    check(f"tools/list matches {expect} access", sorted(listed) == sorted(wanted),
          f"missing {sorted(set(wanted) - set(listed))}, extra {sorted(set(listed) - set(wanted))}")
    if expect != "full" and set(FULL) & set(listed):
        report("FAIL", "append only is in force", "tools that change things are offered; no write was tried")
        return

    locked_checks(link, options, expect)

    mark = uuid.uuid4().hex[:8]
    title, mention = f"Probe harbour {mark}", f"Probe walk {mark}"
    target = source = task = None
    if expect != "read":
        value = shows("write_note", link, {"title": title, "body": "Invented text: boats lie here.",
                      "folder": "Probe", "tags": ["probe"]}, lambda v: v["note"]["title"] == title)
        target = value and value["note"]
        value = shows("write_note", link, {"title": mention, "body": f"A walk to {title} and back."},
                      lambda v: v["note"]["id"], "call write_note (second note)")
        source = value and value["note"]
        value = shows("create_task", link, {"title": f"Probe task {mark}", "priority": "low", "due": "2030-01-15"},
                      lambda v: v["task"]["status"] == "todo")
        task = value and value["task"]
    if target:
        key = target["id"]
    else:
        notes = resources(link)
        key = notes[0]["uri"].rsplit("/", 1)[1] if notes else None

    shows("brain_overview", link, {}, lambda v: v["counts"]["notes"] >= 0)
    shows("search_notes", link, {"query": title if target else "note", "limit": 5},
          lambda v: v["results"] if target else "results" in v)
    if key:
        shows("read_note", link, {"idOrTitle": key}, lambda v: v["note"]["id"] == key)
        uri = f"mercury://note/{key}"
        _, answer = link.request("resources/read", {"uri": uri})
        check("resources/read", bool((answer.get("result") or {}).get("contents")), brief(answer))
    else:
        report("SKIP", "call read_note", "the vault has no note that can be read")
    shows("ask_mind", link, {"query": "where do the boats lie", "limit": 3}, lambda v: "citations" in v)
    shows("list_tasks", link, {"status": "all"}, lambda v: isinstance(v["tasks"], list))
    shows("list_meetings", link, {}, lambda v: isinstance(v["meetings"], list))
    shows("find_unlinked_mentions", link, {"noteId": target["id"]} if target else {},
          lambda v: "unlinkedMentions" in v)
    shows("graph_explore", link, {}, lambda v: "total_nodes" in v)
    shows("proactive_insights", link, {}, lambda v: v is not None)
    shows("list_skills", link, {}, lambda v: isinstance(v["skills"], list))
    value = shows("list_orbs", link, {}, lambda v: isinstance(v["orbs"], list))
    orbs = value["orbs"] if value else []
    shows("list_connectors", link, {}, lambda v: isinstance(v["connectors"], list))
    shows("genui_visualize", link, {"prompt": "boats in the harbour"}, lambda v: v["genui"])

    if expect == "read":
        refused("read access refuses write_note", link, "write_note", {"title": title, "body": "x"}, "only read")
        refused("read access refuses create_task", link, "create_task", {"title": title}, "only read")
        refused("read access refuses run_orb", link, "run_orb", {"orbId": "orb_made_up"}, "only read")
        refused("read access refuses saving a page", link, "genui_visualize",
                {"prompt": "boats", "saveAsTitle": title}, "only read")
        refused("read access refuses link_mention", link, "link_mention",
                {"sourceNoteId": "a", "targetNoteId": "b"}, "only read")
        refused("read access refuses update_task_status", link, "update_task_status",
                {"taskId": "a", "status": "done"}, "only read")
    else:
        shows("genui_visualize", link, {"prompt": "boats", "saveAsTitle": f"Probe page {mark}"},
              lambda v: v["savedView"], "call genui_visualize (saved)")
        if orbs:
            shows("run_orb", link, {"orbId": orbs[0]["id"], "prompt": "Probe run", "triggerKey": f"probe-{mark}"},
                  lambda v: v["run"])
        else:
            report("SKIP", "call run_orb", "the vault has no automation; make one in Mercury and run again")
            refused("run_orb refuses a made-up automation", link, "run_orb", {"orbId": "orb_made_up"}, "")

    if expect != "read" and target and source and task:
        change = {"id": target["id"], "version": target["version"], "title": title, "body": "OVERWRITTEN"}
        linking = {"sourceNoteId": source["id"], "targetNoteId": target["id"]}
        moving = {"taskId": task["id"], "status": "done"}
        if expect == "append":
            refused("append only refuses overwriting a note", link, "write_note", change, "not change what exists")
            refused("append only refuses link_mention", link, "link_mention", linking, "not change what exists")
            refused("append only refuses update_task_status", link, "update_task_status", moving,
                    "not change what exists")
            tool(link, "write_note", {"title": title, "body": "Same title, another note."})
            _, value, _ = tool(link, "read_note", {"idOrTitle": target["id"]})
            _, other, _ = tool(link, "read_note", {"idOrTitle": source["id"]})
            _, tasks, _ = tool(link, "list_tasks", {})
            state = [t["status"] for t in tasks["tasks"] if t["id"] == task["id"]]
            check("what existed is unchanged",
                  "boats lie here" in value["note"]["body"] and f"[[{title}" not in other["note"]["body"]
                  and state == ["todo"], brief([value["note"]["body"], other["note"]["body"], state]))
        else:
            report("SKIP", "append only refusals", "run again with append only on and --expect append")
            shows("link_mention", link, linking, lambda v: v["ok"])
            shows("update_task_status", link, moving, lambda v: v["task"]["status"] == "done")
            shows("write_note", link, change, lambda v: "OVERWRITTEN" in v["note"]["body"],
                  "call write_note (change, full access)")
            refused("an old version is refused", link, "write_note", change, "changed somewhere else")
    elif expect != "read":
        report("FAIL", "append only refusals", "not checked because the notes or the task could not be made")

    for name, args in [("delete_note", {"id": key}), ("delete_task", {"id": task and task["id"]}),
                       ("no_such_tool", {})]:
        _, answer = link.request("tools/call", {"name": name, "arguments": args})
        check(f"unknown tool {name} is refused", error_code(answer) == -32602, brief(answer))
    _, answer = link.request("notes/delete", {"id": key})
    check("unknown method is refused", error_code(answer) == -32601, brief(answer))
    if key:
        _, value, _ = tool(link, "read_note", {"idOrTitle": key})
        check("the note is still there", isinstance(value, dict) and value["note"]["id"] == key, brief(value))
    refused("an unknown argument is refused", link, "search_notes", {"query": "x", "path": "/etc"}, "no argument")

    status, answer = link.raw(b'{"jsonrpc": "2.0", "id": 1, "method":', None)
    check("broken JSON is refused", error_code(answer) == -32700, f"{status} {brief(answer)}")

    big = "harbour " * (options.large_bytes // 8)
    try:
        status, answer = link.request("tools/call", {"name": "search_notes", "arguments": {"query": big}}, wait=20)
        ok = status == 413 or "result" in answer or "error" in answer
        report("PASS" if ok else "FAIL", f"very large input ({len(big)} bytes) gets an answer",
               f"HTTP {status}" if isinstance(link, Http) else "result" if "result" in answer else brief(answer))
    except Stopped as why:
        report("FAIL", f"very large input ({len(big)} bytes) gets an answer", str(why))
    _, answer = link.request("ping")
    check("still answering after large input", answer.get("result") == {}, brief(answer))


def wrong_tokens(options):
    for label, token in [("wrong token", "mcy_" + "0" * 64), ("no token", "")]:
        link = Stdio(options.stdio, token) if options.stdio else Http(options.http, token)
        try:
            for method, params in [("tools/list", {}),
                                   ("tools/call", {"name": "brain_overview", "arguments": {}})]:
                status, answer = link.request(method, params)
                ok = error_code(answer) == ACCESS_ERROR and (options.stdio or status == 401)
                check(f"{label} is refused for {method}", ok, f"{status} {brief(answer)}")
        except Stopped as why:
            report("FAIL", f"{label} is refused", str(why))
        finally:
            link.close()


def main():
    argv = sys.argv[1:]
    command = None
    # Everything after --stdio is the program and its arguments, so the probe's options come first.
    if "--stdio" in argv:
        at = argv.index("--stdio")
        argv, command = argv[:at], argv[at + 1:]
    p = argparse.ArgumentParser(description=__doc__, usage="%(prog)s [options] (--http URL --vault DIR | --stdio PROGRAM mcp --vault DIR)")
    p.add_argument("--http", help="address of Mercury's /mcp on this computer")
    p.add_argument("--vault", help="with --http: the vault folder that the server serves")
    p.add_argument("--expect", choices=["read", "append", "full", "revoked"], default="append",
                   help="what the token may do (default: append, as with append only on)")
    p.add_argument("--token-env", default="MERCURY_MCP_TOKEN", help="environment variable holding the token")
    p.add_argument("--locked-title", help="title of a note locked in Mercury")
    p.add_argument("--locked-text", help="words from its body, sent as arguments")
    p.add_argument("--locked-secret", help="another word from its body, never sent and never to be seen")
    p.add_argument("--skip-locked", action="store_true", help="report the locked note checks as SKIP")
    p.add_argument("--large-bytes", type=int, default=4_000_000)
    options = p.parse_args(argv)
    options.stdio = command

    if command is not None:
        if options.http or not command or "--vault" not in command[:-1]:
            p.error("--stdio needs a program followed by: mcp --vault <folder>")
        vault = command[command.index("--vault") + 1]
    else:
        if not (options.http and options.vault):
            p.error("give --http URL --vault DIR, or --stdio PROGRAM mcp --vault DIR")
        url = urllib.parse.urlsplit(options.http)
        if url.scheme != "http" or url.hostname not in ("127.0.0.1", "localhost", "::1"):
            p.error("only http addresses on this computer are allowed")
        vault = options.vault
    vault = os.path.realpath(vault)
    if not any("Test" in part for part in os.path.normpath(vault).split(os.sep)[-2:]):
        sys.exit('Refused: the vault folder, or the one it lies in, must contain "Test".')
    if not os.path.isdir(vault):
        sys.exit(f"Refused: there is no folder {vault}.")
    token = os.environ.get(options.token_env, "")
    if not token:
        sys.exit(f"Set {options.token_env} to a token from Mercury, Settings > Connections.")

    started = time.monotonic()
    link = Stdio(command, token) if command else Http(options.http, token)
    try:
        run(link, options, vault)
    except Stopped as why:
        report("FAIL", "the connection held", str(why))
    except (KeyError, TypeError, IndexError, AttributeError, OSError) as why:
        report("FAIL", "the answers had the expected shape", f"{type(why).__name__}: {why}")
    finally:
        left = link.close()
    if command:
        check("the program ends when its input closes", left, "it had to be stopped")
    if options.expect != "revoked":
        wrong_tokens(options)
    print(f"{results['PASS']} passed, {results['FAIL']} failed, {results['SKIP']} skipped "
          f"in {time.monotonic() - started:.1f} s")
    sys.exit(1 if results["FAIL"] else 0)


if __name__ == "__main__":
    main()
