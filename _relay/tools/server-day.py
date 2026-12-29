#!/usr/bin/env python3
"""server-day.py <program> <interface folder> [hours] [pause in seconds]
server-day.py check <folder of a day that was kept with KEEP=1>      only the checks at the end, once more

Two made-up people use one Mercury server for a day, and one of their Macs is off for half of it.
The program is started the way a host starts it and spoken to only through its own addresses.

  first quarter    Ana (the owner) and Ben both work
  middle half      Ana's Mac is off: not one request of hers. Ben goes on. Ana's hourly schedule runs
      at 40 %      Ben closes his window too while an agent is writing for two minutes: nobody is there
      at 50 %      a new version is deployed: the server is stopped politely and started again
      at 62 %      the machine dies: the server is killed and started again
  last quarter     Ana opens her Mac again, with the sign-in she had. Both work
  the end          Back up now; the backup goes onto an empty server with the command of the guide

What is checked: whatever the server confirmed is there at the end, on the old server and on the restored
one, with its words and its owner; neither person was ever sent a word of the other's private things;
the schedule ran every hour; the agent finished while nobody was there; memory does not grow.
Needs a model on 127.0.0.1:1234 (_relay/tools/scripted_model.py). Everything lies in a temporary folder."""
import datetime, http.client, json, os, random, re, secrets, shutil, signal, socket, sqlite3, subprocess, sys, tempfile, threading, time

KEPT = json.load(open(sys.argv[2] + "/day.json")) if sys.argv[1] == "check" else None
PROGRAM, PAGES = (KEPT["program"], KEPT["pages"]) if KEPT else sys.argv[1:3]
HOURS, PAUSE = KEPT["hours"] if KEPT else float((sys.argv[3:] + ["10"])[0]), float((sys.argv[4:] + ["90"])[0])
LENGTH = HOURS * 3600
WORDS = "ferry harbor budget contract Northwind kiln glaze invoice deadline Friday review draft offer supplier garden launch plan risk travel hotel team lead quarter target report figure".split()
MODEL = "LM Studio · scripted-test"
folder = sys.argv[2] if KEPT else tempfile.mkdtemp(prefix="mercury-day-")
faults, ledger, sizes, down, people, running, lock = [], [], [], [], [], [], threading.Lock()
over = threading.Event()


def sleeps():
    """When this Mac was asleep, as (from, to). What falls due meanwhile can only start once it is awake."""
    if sys.platform != "darwin": return []
    spans, since = [], None
    for line in subprocess.run(["pmset", "-g", "log"], capture_output=True, text=True, errors="replace").stdout.splitlines():
        found = re.match(r"(\S+ \S+ \S+)\s+(Sleep\s+Entering Sleep|(?:Dark)?Wake\s+(?:Dark)?Wake from)", line)
        if not found: continue
        when = datetime.datetime.strptime(found[1], "%Y-%m-%d %H:%M:%S %z").timestamp()
        if found[2].startswith("Sleep"): since = since or when
        elif since: since = spans.append((since, when))
    return spans


def say(*words): print(datetime.datetime.now().strftime("%H:%M:%S"), *words, flush=True)


class Server:
    def __init__(self, name, key=None, port=None):
        self.data, self.log = f"{folder}/{name}/data", f"{folder}/{name}/log"
        os.makedirs(self.data, 0o700, exist_ok=True)
        # Below the ports the system hands out by itself, or another program has it while this server is away.
        self.port = port or next(n for n in random.sample(range(20000, 32000), 99) if socket.socket().connect_ex(("127.0.0.1", n)))
        self.at = f"http://localhost:{self.port}"
        self.env = {"PATH": os.environ["PATH"], "HOME": f"{folder}/{name}", "MERCURY_SECRET_KEY": key or secrets.token_hex(32), "MERCURY_KEYCHAIN": "off",
                    "MERCURY_STATE_DIR": f"{folder}/{name}/state", "HOVER_DATA_DIR": f"{folder}/{name}/hover", "MERCURY_PUBLIC_URL": self.at, "MERCURY_INSIDE": "http://127.0.0.1:1234"}

    def start(self):
        with open(self.log, "a") as log:
            self.process = subprocess.Popen([PROGRAM, "server", "--data", self.data, "--host", "127.0.0.1", "--port", str(self.port), "--ui-dir", PAGES], env=self.env, stdout=log, stderr=log)
        for _ in range(600):
            time.sleep(.05)
            if self.process.poll() is not None: sys.exit(open(self.log).read()[-3000:])
            try:
                line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=2)
                line.request("GET", "/healthz", headers={"Host": f"localhost:{self.port}"})
                line.getresponse().read()
                return self
            except OSError: pass
        sys.exit("the server did not answer within 30 seconds")

    def stop(self, how):
        self.process.send_signal(how)
        self.process.wait(30)

    def command(self, *words, **more):
        done = subprocess.run([PROGRAM, *words], env={**self.env, **more}, capture_output=True, text=True, stdin=subprocess.DEVNULL)
        if done.returncode: faults.append(f"the command {words[:2]} ended with {done.returncode}: {(done.stderr or done.stdout)[-300:]}")
        return done.stdout

    def size(self):
        return int(subprocess.run(["/bin/ps", "-o", "rss=", "-p", str(self.process.pid)], capture_output=True, text=True).stdout or 0) / 1024


class Person:
    """One person with one browser window. `mark` stands in all their private things, `never` in the other's."""

    def __init__(self, server, name):
        self.server, self.name, self.address, self.cookie = server, name, f"{name.lower()}@example.invalid", ""
        self.mark, self.password, self.never = f"only-{name.lower()}-{secrets.token_hex(4)}", secrets.token_hex(12), None
        self.here, self.asked = threading.Event(), 0

    def ask(self, path, body=None, sure=True):
        """One request. While the server is away the page waits and asks again; a change is not sent twice."""
        head = {"Host": f"localhost:{self.server.port}", "Origin": self.server.at, "X-Mercury": "local", "Content-Type": "application/json", "Cookie": self.cookie}
        until = time.time() + 90
        while True:
            try:
                line = http.client.HTTPConnection("127.0.0.1", self.server.port, timeout=60)
                line.request("GET" if body is None else "POST", path, None if body is None else json.dumps(body).encode(), head)
                answer = line.getresponse()
                text = answer.read().decode(errors="replace")
                line.close()
                break
            except (OSError, http.client.HTTPException) as why:
                if body is not None: return None
                if time.time() > until: faults.append(f"{self.name}: {path.split('?')[0]} did not answer for 90 seconds: {why}"); return None
                time.sleep(1)
        self.asked += 1
        if answer.getheader("set-cookie"): self.cookie = answer.getheader("set-cookie").split(";")[0]
        if self.never and self.never in text: faults.append(f"{self.name} was sent private words of the other: {path.split('?')[0]}")
        if answer.status >= 400:
            if sure: faults.append(f"{self.name}: {path.split('?')[0]} {answer.status} {text[:200]}")
            return None
        return json.loads(text) if text[:1] in "{[" else {}

    def act(self, op, body): return self.ask(f"/api/w/{self.workspace}/action/{op}", body)

    def join(self, link):
        self.ask("/api/door/join", {"code": link.split("#")[1], "address": self.address, "name": self.name, "password": self.password, "device": "Browser"})

    def look(self):
        """What an open window does: asks for news and loads what changed."""
        seen = None
        while not over.is_set():
            if not self.here.is_set(): time.sleep(1); continue
            now = self.ask(f"/api/w/{self.workspace}/revision") or {}
            if (now.get("workspace"), now.get("user")) != seen:
                seen = now.get("workspace"), now.get("user")
                self.ask("/api/session")
                self.ask(f"/api/w/{self.workspace}")
            over.wait(2)

    def note_down(self, kind, made, words, shared=False):
        if made is None: return
        if isinstance(made.get("note"), dict): made = made["note"]
        with lock: ledger.append({"kind": kind, "id": made["id"], "owner": self.address, "words": words, "shared": shared, "away": not all(p.here.is_set() for p in people)})

    def work(self):
        while not over.is_set():
            if not self.here.is_set(): time.sleep(1); continue
            pick, tale = random.random(), " ".join(random.choices(WORDS, k=6))
            if pick < .25: self.note_down("todo", self.act("todo.create", {"title": f"{self.mark} {tale}"}), tale)
            elif pick < .5: self.note_down("note", self.ask("/api/notes", {"title": f"{tale} {secrets.token_hex(2)}", "body": f"{self.mark} {tale}"}), tale)
            elif pick < .65: self.note_down("job", self.act("job.send", {"thread": self.own, "prompt": f"{self.mark} {tale}"}), tale)
            elif pick < .85: self.note_down("job", self.act("job.send", {"thread": self.desk, "prompt": f"For both of us: {tale}"}), tale, shared=True)
            elif pick < .95: self.ask("/api/search?q=" + random.choice(WORDS))
            else: self.act("today.read", {})
            over.wait(random.uniform(.5, 1.5) * PAUSE)


def rows(data):
    """All entries of a server's database, read from a copy."""
    copy = tempfile.mkdtemp(dir=folder)
    for name in os.listdir(data):
        if name.startswith("workspace.sqlite") and name[16:] in ("", "-wal", "-shm"): shutil.copy(f"{data}/{name}", copy)
    base = sqlite3.connect(f"{copy}/workspace.sqlite")
    table = next(t for (t,) in base.execute("SELECT name FROM sqlite_master WHERE type='table' AND sql LIKE '%kind%' AND sql LIKE '%owner%' AND sql LIKE '%scope%'"))
    columns = [c[1] for c in base.execute(f"PRAGMA table_info({table})")]
    body = next(c for c in columns if c in ("data", "body", "value"))
    return {row[0]: {**json.loads(row[1]), "kind": row[2], "owner": row[3], "created": row[4]} for row in base.execute(f"SELECT id, {body}, kind, owner, created FROM {table}")}


def missing(server, persons):
    """What was confirmed and is not there, or not as it was written."""
    here, gone = rows(server.data), []
    by_address = {p.address: p for p in persons}
    for item in ledger:
        if item["kind"] == "note": found = json.dumps(by_address[item["owner"]].ask(f"/api/notes/{item['id']}", sure=False) or {})
        else:
            entry = here.get(item["id"], {})
            found = json.dumps(entry) if entry.get("owner") == item["owner"] else ""
        if item["words"] not in found: gone.append(f"{item['kind']} {item['id']} of {item['owner']}")
    return gone, here


def restart(server, why, how):
    began = time.time()
    down.append((began, began + 60))
    server.stop(how)
    server.start()
    down[-1] = (began, time.time())
    say(why, f"away for {time.time() - began:.1f} s")


def the_day_again():
    """The server and the people of a day that was kept."""
    ledger.extend(KEPT["ledger"]); faults.extend(KEPT["faults"]); sizes.extend(KEPT["sizes"]); down.extend(KEPT["down"])
    server = Server("company", KEPT["key"], KEPT["port"]).start()
    for kept in KEPT["people"]:
        people.append(Person(server, kept["name"]))
        vars(people[-1]).update(kept)
    return server, people, KEPT["began"], KEPT["hourly"], KEPT["long_run"]


def the_day():
    server = Server("company").start()
    running.append(server)
    link = None
    while not link:
        time.sleep(.1)
        link = next((w.strip('",}') for w in open(server.log).read().replace('"', " ").split() if "/join#" in w), None)
    people.extend(Person(server, name) for name in ("Ana", "Ben"))
    ana, ben = people
    ana.join(link)
    ana.workspace = ben.workspace = ana.ask("/api/workspaces", {"name": "Studio"})["id"]
    ana.act("people.invite", {"address": ben.address})
    ben.join(ana.ask("/api/door/people/link", {"address": ben.address, "workspace": ana.workspace})["link"])
    for person in people: person.agent = person.act("agent.hire", {"name": f"Helper of {person.name}", "purpose": "Repeats", "model": MODEL})
    clerk = ana.act("agent.hire", {"name": "Clerk", "purpose": "Keeps the desk", "model": MODEL})
    room = ana.act("room.save", {"name": "Desk", "agents": [clerk["id"]], "members": [ben.address], "shared": True, "shareAgents": [{"id": clerk["id"], "version": clerk["version"]}]})
    hourly = ana.act("schedule.save", {"name": "Every hour", "agent": ana.agent["id"], "prompt": f"{ana.mark} hourly line", "frequency": "Hourly", "interval": 1, "at": "00:00", "endHour": 23, "days": [0, 1, 2, 3, 4, 5, 6], "zone": "UTC", "enabled": True})
    for person in people:
        entries = person.ask(f"/api/w/{person.workspace}")["entries"]
        person.own = next(e["id"] for e in entries if e["kind"] == "thread" and e.get("target") == person.agent["id"])
        person.desk = next(e["id"] for e in entries if e["kind"] == "thread" and e.get("target") == room["id"])
    ana.never, ben.never = ben.mark, ana.mark
    if faults: sys.exit("\n".join(faults))

    began = time.time()
    at = lambda share: began + LENGTH * share
    say(f"the day begins and lasts {HOURS:g} hours; a change by each about every {PAUSE:.0f} s")
    for person in people:
        person.here.set()
        for part in (person.look, person.work): threading.Thread(target=part, daemon=True).start()
    asked_away, long_run, told = None, None, began
    plan = [(.25, "ana goes"), (.40, "nobody"), (.40 + min(.05, 600 / LENGTH), "ben back"), (.50, "deploy"), (.62, "crash"), (.75, "ana back"), (1, "end")]
    while plan:
        share, what = plan[0]
        if time.time() < at(share):
            sizes.append((time.time() - began, server.size()))
            if time.time() - told > max(LENGTH / 10, 60):
                told = time.time()
                say(f"{(told - began) / 3600:.1f} h: {len(ledger)} things confirmed, {ana.asked + ben.asked} requests, {sizes[-1][1]:.0f} MB, {len(set(faults))} faults", *sorted(set(faults))[:3])
            time.sleep(min(20, max(.2, at(share) - time.time())))
            if server.process.poll() is not None: faults.append(f"the server ended by itself with {server.process.returncode}"); break
            continue
        plan.pop(0)
        if what == "ana goes":
            ana.here.clear(); time.sleep(3); asked_away = ana.asked
            say("Ana's Mac is off")
        elif what == "nobody":
            long_run = ben.act("job.send", {"thread": ben.own, "prompt": "wait 120"})
            ben.here.clear()
            say("Ben closes his window while an agent writes for two minutes; nobody is there")
        elif what == "ben back":
            ben.here.set(); say("Ben is back")
        elif what == "deploy": restart(server, "a new version was deployed;", signal.SIGTERM)
        elif what == "crash": restart(server, "the machine died;", signal.SIGKILL)
        elif what == "ana back":
            if ana.asked != asked_away: faults.append("Ana's Mac asked something while it was off")
            ana.here.set(); say("Ana opens her Mac again, with the sign-in of this morning")
    over.set()
    time.sleep(4)

    # Everything the checks need, so that a mistake in them does not cost the day.
    with open(folder + "/day.json", "w") as kept:
        json.dump({"program": PROGRAM, "pages": PAGES, "hours": HOURS, "began": began, "port": server.port, "key": server.env["MERCURY_SECRET_KEY"], "hourly": hourly["id"],
                   "long_run": (long_run or {}).get("id"), "people": [{k: v for k, v in vars(p).items() if k in ("name", "mark", "password", "never", "cookie", "workspace", "asked")} for p in people],
                   "ledger": ledger, "faults": faults, "sizes": sizes, "down": down}, kept)
    return server, people, began, hourly["id"], (long_run or {}).get("id")


try:
    server, people, began, hourly, long_run = the_day_again() if KEPT else the_day()
    running.append(server)
    ana, ben = people
    at = lambda share: began + LENGTH * share
    say("the day is over; checking")
    for person in people: person.here.set()
    gone, here = missing(server, people)
    runs = sorted((e for e in here.values() if e["kind"] == "job" and e.get("schedule") == hourly), key=lambda e: e["created"])
    first = int(began // 3600 + 1) * 3600
    end = min(time.time(), began + LENGTH)
    due = [t for t in range(first, int(end), 3600) if t < end - 90]
    asleep = sleeps()
    awake = lambda t: next((to for since, to in asleep if since <= t < to), t)
    late = [min((abs(run["created"] / 1000 - awake(t)) for run in runs), default=1e9) for t in due]
    if any(l > 150 for l in late): faults.append(f"the hourly schedule missed {sum(l > 150 for l in late)} of {len(due)} hours")
    if any(run["status"] != "completed" for run in runs): faults.append("runs of the schedule that did not end well: " + ", ".join(run["status"] for run in runs if run["status"] != "completed"))
    alone = here.get(long_run, {})
    if alone.get("status") != "completed": faults.append(f"the run nobody watched ended as {alone.get('status')}")
    unfinished = [e for e in here.values() if e["kind"] == "job" and e.get("status") not in ("completed",)]
    seen_by_ana = {e["id"] for e in ana.ask(f"/api/w/{ana.workspace}")["entries"]}
    shared_away = [i["id"] for i in ledger if i["shared"] and i["away"] and i["owner"] == ben.address]
    if shared_away and shared_away[-1] not in seen_by_ana and here.get(shared_away[-1], {}).get("created", 0) > (time.time() - 3600) * 1000: faults.append("Ana does not see what Ben wrote to the desk while she was away")

    ana.ask("/api/door/confirm", {"password": ana.password}, sure=False)
    # A server shows this key once. A second round of checks takes it from the file.
    key = (KEPT or {}).get("backup_key") or (ana.ask("/api/admin/backup/key", {}) or {}).get("key", "")
    day = json.load(open(folder + "/day.json"))
    json.dump({**day, "backup_key": key}, open(folder + "/day.json", "w"))
    ana.ask("/api/admin/backup", {})
    checked = server.command("backup", "verify", "--data", server.data)
    newest = max((os.path.join(server.data, "backups", n) for n in os.listdir(server.data + "/backups") if n.endswith(".mercurybackup")), key=os.path.getmtime)
    second = Server("restored-" + secrets.token_hex(3))
    running.append(second)
    second.command("restore", "--data", second.data, newest, MERCURY_BACKUP_KEY=key)
    second.start()
    again = []
    for person in people:
        other = Person(second, person.name)
        other.password, other.mark, other.never, other.workspace = person.password, person.mark, person.never, person.workspace
        other.ask("/api/door/sign-in", {"address": other.address, "password": other.password, "device": "Browser"})
        again.append(other)
    gone_after, _ = missing(second, again)

    kinds = {k: sum(i["kind"] == k for i in ledger) for k in ("todo", "note", "job")}
    calm = [s for t, s in sizes if t > min(600, LENGTH / 10)] or [0]
    log = [l for l in open(server.log, errors="replace") if " ERROR " in l or "panicked" in l]
    print(f"\n{HOURS:g} hours, two people, {ana.asked + ben.asked} requests")
    print(f"confirmed by the server: {kinds['todo']} to-dos, {kinds['note']} notes, {kinds['job']} messages to agents; {sum(i['away'] for i in ledger)} of them while a Mac was off")
    print(f"missing at the end: {len(gone)}; missing on the restored server: {len(gone_after)}", *(gone + gone_after)[:10])
    print(f"hourly schedule: {len(runs)} runs for {len(due)} full hours, at most {max(late, default=0):.0f} s from the hour" + (f" or from when this Mac woke up, which it did after {n} of them" if (n := sum(awake(t) > t for t in due)) else "") + (f", {sum(1 for t in due if at(.25) < t < at(.75))} of the hours while its owner's Mac was off" if due else ""))
    print(f"agent runs that did not end well: {len(unfinished)}" + (" (" + ", ".join(sorted({e.get('status', '?') for e in unfinished})) + ")" if unfinished else ""))
    print("the run nobody watched:", alone.get("status"))
    print(f"away: deploy {down[0][1] - down[0][0]:.1f} s, crash {down[1][1] - down[1][0]:.1f} s" if len(down) == 2 else "")
    third = max(1, len(calm) // 3)
    print(f"memory: {sum(calm[:third]) / third:.0f} MB in the first third, {sum(calm[-third:]) / third:.0f} MB in the last, {max(calm):.0f} MB at most; {server.size():.0f} MB now")
    print("backup checked by the command:", " ".join(checked.split())[:200])
    print("errors in the server's log:", len(log), *[l.strip()[:200] for l in log[:5]])
    print("faults:", "none" if not faults and not gone and not gone_after else "")
    for f in sorted(set(faults)): print("  ", faults.count(f), "x", f)
    second.stop(signal.SIGTERM)
finally:
    over.set()
    for one in running:
        if hasattr(one, "process") and one.process.poll() is None: one.stop(signal.SIGTERM)
    if not os.environ.get("KEEP") and not KEPT: shutil.rmtree(folder, ignore_errors=True)
    else: print("kept:", folder)
