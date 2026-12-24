"""A fake server for CI tests. It pretends to be whisper, ElevenLabs, and Cerebras.

mock.py <port> [cert.pem key.pem]   (with a certificate, it is served over TLS)
"""
import asyncio, audioop, base64, json, os, subprocess, sys, time
from aiohttp import WSMsgType, web

SAID = json.loads(os.environ.get("SAID", "null")) or [
    "Buka TextEdit", "tulis halo dari obrolan di dokumen baru", "oke makasih", "udahan"]
# Joki only speaks short sentences. Long ones are written on the screen. A script for tests that use
# the real Whisper: the keywords, and the intended command.
CUES = json.loads(os.environ.get("SCRIPT", "{}"))
STORY = os.environ.get("STORY") or "Dulu ada kuda balap yang nggak pernah menang di kampung nelayan sebelah utara sana"
# Internet speech recognizers are sometimes late. These seconds are added to every answer.
SLOW = float(os.environ.get("SLOW", "0"))
START = time.time()
heard = 0


def log(*a):
    print(f"{time.time() - START:7.2f}", *a, flush=True)


def next_line():
    global heard
    text = SAID[heard] if heard < len(SAID) else "gema"
    heard += 1
    return text


async def whisper(req):
    form = await req.post()
    wav = form["file"].file.read()
    if CUES:
        # What is returned is what was actually heard. If it is a user command, the Indonesian
        # version replaces it.
        begun = time.time()
        open("/tmp/still-listening", "w").close()
        await asyncio.sleep(SLOW)
        text = await asyncio.get_running_loop().run_in_executor(None, listen, wav)
        os.path.exists("/tmp/still-listening") and os.remove("/tmp/still-listening")
        said = next((c for k, c in CUES.items() if k in text.lower()), None)
        log(f"{'COMMAND' if said else 'OTHER'} {len(wav)} bytes, {time.time() - begun:.1f} s: {text!r} -> {said!r}")
        return web.json_response({"text": said or text})
    text = next_line()
    log(f"EAR {len(wav)} bytes -> {text!r}")
    return web.json_response({"text": text})


def listen(wav):
    path = f"/tmp/heard-{time.time()}.wav"
    with open(path, "wb") as f:
        f.write(wav)
    # The server has already loaded the model, so it answers as fast as the real service.
    cmd = ["curl", "-s", "-m", "60", "http://127.0.0.1:8098/inference", "-F", f"file=@{path}", "-F", "response_format=text"]
    return " ".join(subprocess.run(cmd, capture_output=True, text=True).stdout.split())


async def realtime(req):
    """Words appear one by one while there is sound, like a real realtime transcription."""
    ws = web.WebSocketResponse()
    await ws.prepare(req)
    log("REALTIME connected", req.headers.get("xi-api-key"), dict(req.query))
    await ws.send_json({"message_type": "session_started"})
    words, loud = None, 0
    async for m in ws:
        if m.type != WSMsgType.TEXT:
            break
        m = json.loads(m.data)
        pcm = base64.b64decode(m["audio_base_64"])
        loud += len(pcm) / 32000 if pcm and audioop.rms(pcm, 2) > 250 else 0
        if words is None and loud > 0.1:
            words = next_line().split()
            log("REALTIME started")
        if words:
            part = " ".join(words[: max(1, int(loud / 0.22))])
            await ws.send_json({"message_type": "partial_transcript", "text": part})
        if m["commit"]:
            # Joki asks for confirmation at every pause, so the rest of the sentence is kept for the
            # next chunk.
            told = max(1, int(loud / 0.22))
            rest = words[told:] if words and told < len(words) * 0.7 else []
            text = " ".join(words[: len(words) - len(rest)] if words else [])
            log(f"REALTIME committed -> {text!r}, {len(rest)} words left")
            await ws.send_json({"message_type": "committed_transcript", "text": text})
            words, loud = rest or None, 0
    return ws


async def speech(req):
    body = await req.json()
    log("VOICE", body["model_id"], repr(body["text"]))
    subprocess.run(["say", "-o", "/tmp/voice.wav", "--data-format=LEI16@22050", body["text"]])
    return web.FileResponse("/tmp/voice.wav")


def call(i, name, **args):
    f = {"name": name, "arguments": json.dumps(args)}
    return {"index": i, "type": "function", "function": f}


async def brain(req):
    body = await req.json()
    prompt = body["messages"][1]["content"][0]["text"]
    goal = prompt.split("<goal>")[1].split("</goal>")[0]
    log("BRAIN", "earlier" if "<earlier>" in prompt else "", repr(goal))
    calls = [
        call(0, "press_key", keys="cmd+n"),
        call(1, "type_text", text="halo dari obrolan"),
        call(2, "done", summary=os.environ.get("ANSWER", "Udah kutulis.")),
    ]
    if "Ketik “" in prompt or "Type “" in prompt:
        calls = calls[2:]
    if "ceritain" in goal:
        calls = [call(0, "done", summary=STORY)]
    if not (body.get("stream") and req.app["tls"]):
        return web.json_response({"choices": [{"message": {"tool_calls": calls}}]})
    res = web.StreamResponse(headers={"content-type": "text/event-stream"})
    await res.prepare(req)
    try:
        for c in calls:
            await asyncio.sleep(0.5)
            await res.write(b"data: " + json.dumps({"choices": [{"delta": {"tool_calls": [c]}}]}).encode() + b"\n\n")
            log("BRAIN sent", c["function"]["name"])
        await res.write(b"data: [DONE]\n\n")
    except ConnectionError:
        log("BRAIN cancelled")
    return res


async def models(_):
    return web.json_response({"data": [{"id": "fake"}]})


app = web.Application(client_max_size=64 << 20)
app["tls"] = len(sys.argv) > 2
app.add_routes([
    web.get("/v1/models", models),
    web.post("/v1/audio/transcriptions", whisper),
    web.post("/v1/chat/completions", brain),
    web.get("/v1/speech-to-text/realtime", realtime),
    web.post("/v1/text-to-speech/{voice}", speech),
])
tls = None
if app["tls"]:
    import ssl
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(*sys.argv[2:4])
web.run_app(app, host="127.0.0.1", port=int(sys.argv[1]), ssl_context=tls, print=None)
