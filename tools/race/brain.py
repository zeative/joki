#!/usr/bin/env python3
"""An OpenAI-compatible server on a socket, answered by the Claude Code that is signed in outside. Nothing of the
sign-in goes to the other side. brain.py <socket> <claude> <log>"""
import json, os, queue, socketserver, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler

TAG = __import__("re").compile(r"</?\w*:?invoke[^>]*>")
SOCK, CLAUDE, LOG = sys.argv[1:4]
notes = tempfile.mkdtemp()
log = open(LOG, "a", buffering=1)
ready, lock = {}, threading.Lock()


def start(model, system):
    path = os.path.join(notes, f"{abs(hash(system))}.md")
    open(path, "w").write(system)
    env = dict(os.environ, CLAUDE_CODE_DISABLE_CLAUDE_MDS="1", CLAUDE_CODE_DISABLE_AUTO_MEMORY="1")
    return subprocess.Popen([CLAUDE, "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--include-partial-messages", "--no-session-persistence", "--strict-mcp-config", "--disable-slash-commands", "--no-chrome",
        "--tools", "", "--setting-sources", "", "--model", model, "--effort", "low", "--system-prompt-file", path],
        cwd=notes, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)


def take(model, system):
    """One that already runs, as a server would, and the next ones behind it."""
    key = (model, system)
    with lock:
        shelf = ready.setdefault(key, [])
        shelf[:] = [p for p in shelf if p[0].poll() is None]
        p, since = shelf.pop(0) if shelf else (start(model, system), time.time())
        while len(shelf) < 2:
            shelf.append((start(model, system), time.time()))
    return p, time.time() - since


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def address_string(self): return "local"
    def log_message(self, *a): pass
    def do_POST(self):
        q = json.loads(self.rfile.read(int(self.headers["content-length"])))
        system = "\n\n".join(m["content"] for m in q["messages"] if m["role"] == "system")
        content = []
        for m in q["messages"]:
            if m["role"] == "system": continue
            c = m["content"]
            for part in [{"type": "text", "text": c}] if isinstance(c, str) else c:
                if part["type"] == "text": content.append(part)
                else:
                    kind, data = part["image_url"]["url"][5:].split(";base64,", 1)
                    content.append({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
        ask = json.dumps({"type": "user", "message": {"role": "user", "content": content}}).encode() + b"\n"
        p, age = take(q["model"], system)
        t0 = time.time(); first = None; said = ""; used = {}; again = 0; held = ""
        p.stdin.write(ask); p.stdin.flush()
        self.send_response(200); self.send_header("content-type", "text/event-stream"); self.send_header("connection", "close"); self.end_headers()
        def out(o): self.wfile.write(b"data: " + (o if isinstance(o, bytes) else json.dumps(o).encode()) + b"\n\n"); self.wfile.flush()
        try:
            while line := p.stdout.readline():
                v = json.loads(line)
                if said.count("<invoke") > 1 and again < 3:
                    # A fault of this way to the model, not of the one who asks: it calls tools that are not there.
                    p.kill(); again += 1; said = held = ""; p, _ = take(q["model"], system); p.stdin.write(ask); p.stdin.flush(); continue
                if v["type"] == "stream_event" and v["event"]["type"] == "content_block_delta" and v["event"]["delta"]["type"] == "text_delta":
                    first = first or time.time(); t = v["event"]["delta"]["text"]; said += t; held += t
                    # Whole lines, without the marks of the calls that this way to the model adds.
                    if "\n" in held: whole, held = held.rsplit("\n", 1); out({"choices": [{"index": 0, "delta": {"content": TAG.sub("", whole) + "\n"}}]})
                if v["type"] == "result":
                    used = v.get("usage") or {}
                    if not TAG.sub("", said).strip() and again < 3:
                        p.kill(); again += 1; said = held = ""; p, _ = take(q["model"], system); p.stdin.write(ask); p.stdin.flush(); continue
                    if held: out({"choices": [{"index": 0, "delta": {"content": TAG.sub("", held)}}]})
                    if v.get("is_error"): out({"error": {"message": str(v.get("result"))[:200]}})
                    break
            out({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}], "usage": {"prompt_tokens": used.get("input_tokens", 0) + used.get("cache_read_input_tokens", 0) + used.get("cache_creation_input_tokens", 0), "completion_tokens": used.get("output_tokens", 0)}}); out(b"[DONE]")
        except OSError:
            pass
        finally:
            p.kill(); self.close_connection = True
            log.write(json.dumps({"t": t0, "model": q["model"], "warm": round(age, 1), "first": round((first or time.time()) - t0, 2), "all": round(time.time() - t0, 2), "in": used.get("input_tokens"), "cached": used.get("cache_read_input_tokens"), "out": used.get("output_tokens"), "again": again, "said": said[:1500]}) + "\n")


class S(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True
if os.path.exists(SOCK): os.unlink(SOCK)
os.umask(0o177)
S(SOCK, H).serve_forever()
