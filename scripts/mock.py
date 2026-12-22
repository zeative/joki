"""Server tiruan buat tes suara: transkripsi dan otaknya sudah diskenariokan."""
import json, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SAID = ["Buka TextEdit", "tulis halo dari obrolan di dokumen baru", "oke makasih", "udahan"]
START = time.time()
heard = 0


def log(*a):
    print(f"{time.time() - START:7.2f}", *a, flush=True)


def call(name, **args):
    return {"type": "function", "function": {"name": name, "arguments": json.dumps(args)}}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, body):
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        self.reply({"data": [{"id": "tiruan"}]})

    def do_POST(self):
        global heard
        body = self.rfile.read(int(self.headers["content-length"]))
        if self.path.endswith("/audio/transcriptions"):
            text = SAID[heard] if heard < len(SAID) else "gema"
            heard += 1
            log(f"TELINGA {len(body)} byte -> {text!r}")
            return self.reply({"text": text})
        prompt = json.loads(body)["messages"][1]["content"][0]["text"]
        log("OTAK earlier" if "<earlier>" in prompt else "OTAK", "sudah ngetik" if "Ketik" in prompt else "")
        if "Ketik" in prompt:
            calls = [call("done", summary="Udah kutulis.")]
        else:
            calls = [
                call("press_key", keys="cmd+n"),
                call("type_text", text="halo dari obrolan"),
                call("done", summary="Udah kutulis."),
            ]
        self.reply({"choices": [{"message": {"tool_calls": calls}}]})


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
