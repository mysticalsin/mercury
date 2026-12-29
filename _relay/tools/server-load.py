#!/usr/bin/env python3
"""server-load.py <program> <interface folder> [people] [seconds] [records] [pause]

A made-up company on an empty Mercury server on this computer. The program is started the way a host
starts it, and spoken to only through its own addresses. Each person has one window open and does what
the interface does: it listens, asks every 1.5 seconds whether something changed, and then loads the
session and the workspace again. Each makes a change about every <pause> seconds.

Says how long each kind of request took, and how much memory and processor time the server used.
Everything is written to a temporary folder, which is removed at the end."""
import http.client, json, os, random, secrets, shutil, socket, subprocess, sys, tempfile, threading, time

PROGRAM, PAGES = sys.argv[1:3]
PEOPLE, SECONDS, RECORDS, PAUSE = (int(v) for v in (sys.argv[3:] + ["25", "180", "4000", "20"][len(sys.argv) - 3:])[:4])
with socket.create_server(("127.0.0.1", 0)) as free: PORT = free.getsockname()[1]
AT = f"http://localhost:{PORT}"
taken, faults, lock = {}, {}, threading.Lock()
measuring = threading.Event()
over = threading.Event()


class Person:
    def __init__(self, address):
        self.address, self.cookie = address, ""
        self.each = threading.local()

    @property
    def line(self):
        """A browser keeps several connections; here each thread has its own."""
        if not hasattr(self.each, "line"): self.each.line = http.client.HTTPConnection("127.0.0.1", PORT, timeout=60)
        return self.each.line

    def ask(self, what, path, body=None, raw=None, kind="application/json"):
        head = {"Host": f"localhost:{PORT}", "Origin": AT, "X-Mercury": "local", "Content-Type": kind, "Cookie": self.cookie}
        data = raw if raw is not None else None if body is None else json.dumps(body).encode()
        started = time.perf_counter()
        for again in (False, True):
            try:
                self.line.request("GET" if data is None else "POST", path, data, head)
                answer = self.line.getresponse()
                text = answer.read()
                break
            except (http.client.HTTPException, OSError):
                self.line.close()
                if again: raise
        spent = time.perf_counter() - started
        if answer.getheader("set-cookie"): self.cookie = answer.getheader("set-cookie").split(";")[0]
        with lock:
            if measuring.is_set(): taken.setdefault(what, []).append((spent, len(text)))
            if answer.status >= 400: faults.setdefault((what, answer.status, text[:160].decode(errors="replace")), []).append(1)
        if answer.status >= 400 and not measuring.is_set(): sys.exit(f"{what} {path} {answer.status} {text[:300]!r}")
        return json.loads(text) if answer.status < 400 and text[:1] in b"{[" else {}

    def act(self, op, body, what=None): return self.ask(what or op, f"/api/w/{self.workspace}/action/{op}", body)

    def join(self, link, name):
        self.password = secrets.token_hex(12)
        self.ask("join", "/api/door/join", {"code": link.split("#")[1], "address": self.address, "name": name, "password": self.password, "device": "Browser"})

    def listen(self):
        """The open stream of a window. What it says is only counted: the window then looks for itself."""
        line = http.client.HTTPConnection("127.0.0.1", PORT, timeout=120)
        line.request("GET", "/api/events", headers={"Host": f"localhost:{PORT}", "Origin": AT, "X-Mercury": "local", "Cookie": self.cookie})
        stream = line.getresponse()
        while not over.is_set():
            said = stream.readline()
            if not said: break
            if said.startswith(b"event:"): self.woken.set()

    def look(self):
        """What the interface does while a window is in front."""
        seen = -1, -1
        while not over.is_set():
            self.woken.wait(1.5)
            self.woken.clear()
            now = self.ask("is there news", f"/api/w/{self.workspace}/revision")
            if (now.get("workspace"), now.get("user")) != seen:
                seen = now.get("workspace"), now.get("user")
                self.ask("session", "/api/session")
                self.ask("whole workspace", f"/api/w/{self.workspace}")

    def work(self):
        """What the person does. The first change comes at a moment of its own."""
        time.sleep(random.random() * PAUSE)
        while not over.is_set():
            pick = random.random()
            if pick < .35: self.act("todo.create", {"title": random.choice(WORDS) + " " + random.choice(WORDS)}, "write: a to-do")
            elif pick < .6: self.ask("write: a note", "/api/notes", {"title": " ".join(random.choices(WORDS, k=3)), "body": " ".join(random.choices(WORDS, k=120))})
            elif pick < .7: self.upload()
            elif pick < .9: self.ask("search", "/api/search?q=" + random.choice(WORDS))
            else: self.act("today.read", {}, "today")
            over.wait(random.uniform(.5, 1.5) * PAUSE)

    def upload(self):
        mark = secrets.token_hex(8)
        part = f'--{mark}\r\nContent-Disposition: form-data; name="file"; filename="{mark}.txt"\r\nContent-Type: text/plain\r\n\r\n'
        text = " ".join(random.choices(WORDS, k=60_000))
        self.ask("write: a file of 400 KB", f"/api/w/{self.workspace}/upload", raw=f"{part}{text}\r\n--{mark}--\r\n".encode(), kind=f"multipart/form-data; boundary={mark}")


WORDS = "ferry harbor budget contract Northwind kiln glaze invoice deadline Friday review draft offer supplier garden launch plan risk travel hotel server password team lead quarter target report figure".split()
folder = tempfile.mkdtemp(prefix="mercury-load-")
environment = {"PATH": os.environ["PATH"], "HOME": folder, "MERCURY_SECRET_KEY": secrets.token_hex(32), "MERCURY_KEYCHAIN": "off",
               "MERCURY_STATE_DIR": folder + "/state", "HOVER_DATA_DIR": folder + "/hover", "MERCURY_PUBLIC_URL": AT}
os.mkdir(folder + "/data", 0o700)
log = open(folder + "/log", "w+")
began = time.time()
server = subprocess.Popen([PROGRAM, "server", "--data", folder + "/data", "--host", "127.0.0.1", "--port", str(PORT), "--ui-dir", PAGES], env=environment, stdout=log, stderr=log)


def used():
    """Memory in MB and processor seconds so far."""
    size, spent = subprocess.run(["/bin/ps", "-o", "rss=,time=", "-p", str(server.pid)], capture_output=True, text=True).stdout.split()
    minutes, rest = spent.rsplit(":", 1)
    return int(size) / 1024, sum(int(p) * 60 ** i for i, p in enumerate(reversed(minutes.split(":")), 1)) + float(rest)


try:
    link = None
    while not link:
        time.sleep(.05)
        if server.poll() is not None: sys.exit(open(folder + "/log").read())
        link = next((w.strip('",}') for w in open(folder + "/log").read().replace('"', ' ').split() if "/join#" in w), None)
    print(f"started in {time.time() - began:.2f} s, with {used()[0]:.0f} MB")
    owner = Person("person0@example.invalid")
    owner.join(link, "Person 0")
    company = [owner]
    spaces = [owner.ask("workspace", "/api/workspaces", {"name": name})["id"] for name in ("Studio", "Lab")]
    owner.workspace = spaces[0]
    for number in range(1, PEOPLE):
        person = Person(f"person{number}@example.invalid")
        person.workspace = owner.workspace = spaces[number % 2]
        owner.act("people.invite", {"address": person.address})
        person.join(owner.ask("link", "/api/door/people/link", {"address": person.address, "workspace": person.workspace})["link"], f"Person {number}")
        company.append(person)
    owner.workspace = spaces[0]
    for number in range(RECORDS): company[number % PEOPLE].act("todo.create", {"title": f"{WORDS[number % len(WORDS)]} {number}"})
    print(f"{PEOPLE} people, 2 workspaces, {RECORDS} records; with {used()[0]:.0f} MB")

    for person in company:
        person.woken = threading.Event()
        for part in (person.listen, person.look, person.work): threading.Thread(target=part, daemon=True).start()
    time.sleep(5)
    measuring.set()
    (_, before), started, most = used(), time.time(), 0
    while time.time() - started < SECONDS:
        time.sleep(1)
        most = max(most, used()[0])
    (_, after), lasted = used(), time.time() - started
    over.set()
    measuring.clear()
    print(f"\n{SECONDS} seconds with {PEOPLE} open windows and a change by each about every {PAUSE} seconds")
    print(f"{'':28}{'times':>7}{'half under':>12}{'95 % under':>12}{'slowest':>10}{'size':>10}")
    for what, all_of in sorted(taken.items(), key=lambda kind: -len(kind[1])):
        spans = sorted(span for span, _ in all_of)
        at = lambda share: f"{spans[min(len(spans) - 1, int(len(spans) * share))] * 1000:.0f} ms"
        print(f"{what:28}{len(spans):>7}{at(.5):>12}{at(.95):>12}{at(1):>10}{sum(size for _, size in all_of) / len(all_of) / 1024:>7.0f} KB")
    print(f"processor: {(after - before) / lasted * 100:.0f} % of one core; memory at most {most:.0f} MB")
    print(f"database: {sum(os.path.getsize(folder + '/data/' + name) for name in os.listdir(folder + '/data') if name.startswith('workspace.sqlite')) / 1e6:.0f} MB")
    print("refused or failed:", "; ".join(f"{len(times)} x {what}" for what, times in faults.items()) or "nothing")
finally:
    over.set()
    server.terminate()
    server.wait(20)
    shutil.rmtree(folder, ignore_errors=True)
