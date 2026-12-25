#!/usr/bin/env python3
"""Lets a container use the Claude Code or Codex that is signed in outside of it, without its sign-in ever
going inside. Outside: bridge.py serve <socket> claude=<path> codex=<path>. Inside, under the name of the
program and with BRIDGE=<socket>: it passes on its arguments, input and output. Joki's own small server for
the tools listens inside, so the way back to it goes through a second socket."""
import json, os, re, socket, subprocess, sys, tempfile, threading


def pipe(a, b):
    """Everything from one line to the other, both ways."""

    def one(a, b):
        try:
            while d := a.recv(65536):
                b.sendall(d)
            b.shutdown(socket.SHUT_WR)
        except OSError:
            pass

    threading.Thread(target=one, args=(a, b), daemon=True).start()
    one(b, a)


def forward(ear, reach):
    def loop():
        while True:
            try:
                c, _ = ear.accept()
                threading.Thread(target=pipe, args=(c, reach()), daemon=True).start()
            except OSError:
                return

    threading.Thread(target=loop, daemon=True).start()


def unix(where):
    s = socket.socket(socket.AF_UNIX)
    s.connect(where)
    return s


HERE = re.compile(r"http://127\.0\.0\.1:(\d+)/")


def serve(where, programs):
    if os.path.exists(where):
        os.unlink(where)
    s = socket.socket(socket.AF_UNIX)
    s.bind(where)
    os.chmod(where, 0o600)
    s.listen()
    while True:
        c, _ = s.accept()
        threading.Thread(target=run, args=(c, programs, where), daemon=True).start()


def run(c, programs, where):
    f = c.makefile("rb")
    ask = json.loads(f.readline())
    args = ask["args"]
    ears = []
    for i, a in enumerate(args):
        for port in set(HERE.findall(a)):
            ear = socket.create_server(("127.0.0.1", 0))
            ears.append(ear)
            forward(ear, lambda port=port: unix(f"{os.path.dirname(where)}/tools-{port}-{ask['who']}"))
            args[i] = args[i].replace(f"127.0.0.1:{port}/", f"127.0.0.1:{ear.getsockname()[1]}/")
    with tempfile.TemporaryDirectory() as empty:
        for i, text in ask["files"].items():
            args[int(i)] = os.path.join(empty, f"note-{i}.md")
            with open(args[int(i)], "w") as n:
                n.write(text)
        work = os.path.join(empty, "work")
        os.mkdir(work)
        env = dict(os.environ, **ask["env"])
        p = subprocess.Popen([programs[ask["name"]], *args], cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

        def feed():
            try:
                while b := f.read1(65536):
                    p.stdin.write(b)
                    p.stdin.flush()
                    if b[-1:] == b"\0":
                        break
            except OSError:
                pass
            try:
                p.stdin.close()
            except OSError:
                pass

        threading.Thread(target=feed, daemon=True).start()
        try:
            while b := p.stdout.read1(65536):
                c.sendall(b)
        except OSError:
            p.kill()
        p.wait()
    [e.close() for e in ears]
    c.close()


def call():
    args = sys.argv[1:]
    files = {str(i): open(a).read() for i, a in enumerate(args) if i and args[i - 1] == "--system-prompt-file"}
    folder = os.path.dirname(os.environ["BRIDGE"])
    # Every process has its own way back. Joki starts one in advance and may never use it, and then its way ends with it.
    who = os.urandom(6).hex()
    for port in set(HERE.findall(" ".join(args))):
        ear = socket.socket(socket.AF_UNIX)
        ear.bind(f"{folder}/tools-{port}-{who}")
        ear.listen()
        forward(ear, lambda port=int(port): socket.create_connection(("127.0.0.1", port)))
    s = unix(os.environ["BRIDGE"])
    name = os.path.basename(sys.argv[0])
    # What Joki sets for the app itself.
    env = {k: v for k, v in os.environ.items() if k.startswith(("CLAUDE_CODE_DISABLE", "ENABLE_TOOL", "MCP_", "MAX_MCP"))}
    s.sendall(json.dumps({"name": name, "args": args, "files": files, "env": env, "who": who}).encode() + b"\n")

    def feed():
        while b := os.read(0, 65536):
            s.sendall(b)
        s.shutdown(socket.SHUT_WR)

    threading.Thread(target=feed, daemon=True).start()
    while b := s.recv(65536):
        os.write(1, b)
    os._exit(0)


if len(sys.argv) > 1 and sys.argv[1] == "serve":
    serve(sys.argv[2], dict(a.split("=", 1) for a in sys.argv[3:]))
else:
    call()
