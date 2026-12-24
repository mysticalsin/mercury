#!/usr/bin/env python3
"""A pretend LM Studio on this computer, for trying Mercury. It answers what the message asks for:
  wait 30                      writes a word every second, 30 times
  call <tool> {"a": 1}         asks for that tool with these values, then says what the tool gave
  call a {...} then b {...}    one tool after the other
  tools                        names the tools it was offered
  anything else                repeats it
Every request is kept in requests.jsonl beside this file, so a test can read what left Mercury."""
import http.server, json, os, re, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
LOG = os.path.join(HERE, "scripted-requests.jsonl")

def words(content):
    if isinstance(content, str): return content
    if isinstance(content, list): return " ".join(p.get("text", "") for p in content if isinstance(p, dict))
    return ""

def steps(text):
    """The calls a message asks for, in order."""
    out, at = [], text.find("call ")
    while at >= 0:
        m = re.match(r"(?:call|then)\s+([\w.\-]+)\s*", text[at:])
        if not m: break
        at += m.end()
        given = "{}"
        if text[at:at + 1] == "{":
            value, end = json.JSONDecoder().raw_decode(text[at:])
            given, at = json.dumps(value), at + end
        out.append((m.group(1), given))
        rest = text[at:]
        lead = len(rest) - len(rest.lstrip())
        if rest.lstrip().startswith("then "): at += lead
        else: break
    return out

def answer(body):
    messages = body.get("messages", [])
    last = max((i for i, m in enumerate(messages) if m.get("role") == "user"), default=-1)
    asked = words(messages[last].get("content")) if last >= 0 else ""
    results = [m for m in messages[last + 1:] if m.get("role") == "tool"]
    offered = [t["function"]["name"] for t in body.get("tools", []) if "function" in t]
    if m := re.search(r"\bwait (\d+)", asked):
        return "slow", int(m.group(1))
    calls = steps(asked)
    if len(results) < len(calls):
        name, given = calls[len(results)]
        full = next((o for o in offered if o == name or o.endswith("__" + name) or o.endswith("." + name)), None)
        return ("call", (full, given)) if full else ("say", f"I was not offered a tool called {name}. I have: {', '.join(offered)}")
    if results:
        return "say", "The tool gave: " + words(results[-1].get("content"))[:1500]
    if re.search(r"\btools\b", asked): return "say", "I have: " + ", ".join(offered)
    return "say", "You said: " + asked[-600:]

class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def json(self, value, code=200):
        data = json.dumps(value).encode()
        self.send_response(code); self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_GET(self):
        if self.path.startswith("/v1/models"): return self.json({"data": [{"id": "scripted-test", "object": "model"}]})
        self.json({"error": "not here"}, 404)
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        with open(LOG, "a") as f: f.write(json.dumps({"at": time.time(), "path": self.path, "body": body}) + "\n")
        if not self.path.startswith("/v1/chat/completions"): return self.json({"error": "not here"}, 404)
        kind, what = answer(body)
        if not body.get("stream"):
            message = {"role": "assistant", "content": what if kind == "say" else "Done."}
            if kind == "call":
                message = {"role": "assistant", "content": None, "tool_calls": [{"id": "c1", "type": "function", "function": {"name": what[0], "arguments": what[1]}}]}
            return self.json({"choices": [{"index": 0, "message": message, "finish_reason": "stop"}], "usage": {"prompt_tokens": 10, "completion_tokens": 5}})
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.send_header("connection", "close"); self.end_headers()
        def send(delta, finish=None, usage=None):
            piece = {"id": "x", "object": "chat.completion.chunk", "model": "scripted-test", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
            if usage: piece["usage"] = usage
            self.wfile.write(b"data: " + json.dumps(piece).encode() + b"\n\n"); self.wfile.flush()
        try:
            if kind == "slow":
                for i in range(what): send({"content": f"{i + 1} "}); time.sleep(1)
                send({"content": "Done."})
            elif kind == "call":
                send({"tool_calls": [{"index": 0, "id": f"c{int(time.time() * 1000)}", "type": "function", "function": {"name": what[0], "arguments": what[1]}}]})
            else:
                for word in re.findall(r"\S+\s*", what): send({"content": word})
            send({}, "tool_calls" if kind == "call" else "stop", {"prompt_tokens": 12, "completion_tokens": 7, "total_tokens": 19})
            self.wfile.write(b"data: [DONE]\n\n"); self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError): pass
        self.close_connection = True

if __name__ == "__main__":
    http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 1234), Handler).serve_forever()
