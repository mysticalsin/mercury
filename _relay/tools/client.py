"""A small client for a Mercury on this computer: the same calls the page makes. For tests with made-up data."""
import http.client, json, time, uuid
class Refused(Exception):
    def __init__(self, status, detail): super().__init__(f"{status} {detail}"); self.status, self.detail = status, detail
class Mercury:
    def __init__(self, port, token=None, cookie=None, host="127.0.0.1"):
        self.host, self.port, self.cookie, self.epoch, self.instance = host, port, cookie, None, None
        if token:
            status, headers, _ = self.raw("GET", "/?k=" + token)
            self.cookie = "; ".join(v.split(";")[0] for k, v in headers if k.lower() == "set-cookie")
            assert self.cookie, f"no sign-in, status {status}"
        self.session()
    def raw(self, method, path, body=None, headers=None, timeout=60):
        c = http.client.HTTPConnection(self.host, self.port, timeout=timeout)
        h = {"X-Mercury": "local", "Origin": f"http://{self.host}:{self.port}", **(headers or {})}
        if self.cookie: h["Cookie"] = self.cookie
        if self.epoch is not None: h["X-Session-Epoch"] = str(self.epoch)
        if self.instance: h["X-Account-Instance"] = self.instance
        if body is not None and not isinstance(body, bytes): body = json.dumps(body).encode(); h.setdefault("Content-Type", "application/json")
        c.request(method, path, body, h); r = c.getresponse(); data = r.read(); c.close()
        return r.status, r.getheaders(), data
    def api(self, path, data=None, method=None, nonce=None, **more):
        status, headers, body = self.raw(method or ("GET" if data is None else "POST"), "/api/" + path, data, {"X-Request-Id": nonce} if nonce else None, **more)
        try: value = json.loads(body)
        except ValueError: value = body
        if status >= 400: raise Refused(status, value.get("detail") if isinstance(value, dict) else value[:200])
        return value
    def session(self):
        s = self.api("session"); self.epoch, self.instance = s["local"]["epoch"], s["user"]["instance"]
        self.wid = s["workspaces"][0]["id"] if s["workspaces"] else None
        return s
    def ws(self): return self.api("w/" + self.wid)
    def act(self, op, data=None): return self.api(f"w/{self.wid}/action/{op}", data or {}, nonce=str(uuid.uuid4()))
    def all(self, kind): return [e for e in self.ws()["entries"] if e.get("kind") == kind]
    def get(self, key): return next((e for e in self.ws()["entries"] if e["id"] == key), None)
    def wait(self, job, until=("completed", "failed", "waiting", "cancelled", "stopped"), seconds=60):
        end = time.time() + seconds
        while time.time() < end:
            j = self.get(job)
            if j and j["status"] in until: return j
            time.sleep(.5)
        return self.get(job)
