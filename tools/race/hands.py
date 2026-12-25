"""Freefall's own command line with hands and eyes for X11, which it does not have. Everything it decides stays its own."""
import os, socket, subprocess, sys, threading, time

def forward():
    s = socket.create_server(("127.0.0.1", 9100))
    def pipe(a, b):
        try:
            while d := a.recv(65536): b.sendall(d)
            b.shutdown(socket.SHUT_WR)
        except OSError: pass
    while True:
        c, _ = s.accept(); u = socket.socket(socket.AF_UNIX); u.connect("/bridge/brain")
        threading.Thread(target=pipe, args=(c, u), daemon=True).start(); threading.Thread(target=pipe, args=(u, c), daemon=True).start()
threading.Thread(target=forward, daemon=True).start()

from freefall.types import DisplayGeometry
from freefall.capture import displays
from freefall.act import backend, events
from freefall.safety import gate
import freefall.safety, freefall.act.focus

def do(*a): subprocess.run(["xdotool", *map(str, a)], check=True)
def where():
    o = dict(l.split("=") for l in subprocess.check_output(["xdotool", "getmouselocation", "--shell"], text=True).split())
    return float(o["X"]), float(o["Y"])
displays.list_displays = lambda: [DisplayGeometry(display_id=1, x=0.0, y=0.0, width_pt=1440.0, height_pt=900.0, scale=1.0, is_main=True)]
displays.cursor_position = where

KEYS = {"return": "Return", "tab": "Tab", "space": "space", "delete": "BackSpace", "escape": "Escape", "forwarddelete": "Delete", "home": "Home", "end": "End", "pageup": "Prior", "pagedown": "Next", "left": "Left", "right": "Right", "up": "Up", "down": "Down", "control": "ctrl", "cmd": "super", "option": "alt", "shift": "shift", "=": "equal", "+": "plus", "-": "minus", "/": "slash", ".": "period", ",": "comma", ";": "semicolon", "'": "apostrophe", "[": "bracketleft", "]": "bracketright", "\\": "backslash", "`": "grave"}
BUTTON = {"left": 1, "middle": 2, "right": 3}
class X11:
    name = "x11"
    def post(self, e):
        k = e.kind
        if k in ("mouse_move", "mouse_drag"): do("mousemove", round(e.x), round(e.y))
        elif k in ("mouse_down", "mouse_up"):
            if e.x is not None: do("mousemove", round(e.x), round(e.y))
            do("mousedown" if k == "mouse_down" else "mouseup", BUTTON[e.button])
        elif k == "scroll":
            do("mousemove", round(e.x), round(e.y))
            for n, up, down in ((e.dy, 4, 5), (e.dx, 6, 7)):
                if n: do("click", "--repeat", abs(n), "--delay", 12, up if n > 0 else down)
        elif k in ("key_down", "key_up"):
            key = KEYS.get(e.key, e.key if len(e.key) == 1 else e.key.upper())
            do("keydown" if k == "key_down" else "keyup", key)
        elif k == "unicode": do("type", "--delay", 6, "--", e.text)
backend.live_backend = X11
freefall.act.focus.make_front_app = lambda: None
import freefall.act.ax; freefall.act.ax.element_chain = lambda x, y: []

async def yes(cmd, verdict):
    print(f"[confirm] yes: {cmd.raw} ({verdict.reason})", flush=True); return True
gate.terminal_confirm = freefall.safety.terminal_confirm = yes

# The list of what can be pressed, as their Mac app sends it with every picture: from the accessibility of the window in front.
if os.environ.get("ELEMENTS", "yes") == "yes":
    import asyncio
    import json
    from freefall import elements as E
    from freefall.act import executor as X
    from freefall.commands import ELEMENT_VERBS, Command
    from freefall.capture import ring as R
    from freefall import brain as B
    store = E.ElementStore()
    def feed(ring, loop):
        last, table, n = -1, None, 0
        eyes = subprocess.Popen(['/opt/ff/bin/python', '/race/tree.py'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        while True:
            f = ring.newest()
            if f is None or f.seq == last: time.sleep(0.02); continue
            last = f.seq
            t0 = time.time()
            eyes.stdin.write('\n'); eyes.stdin.flush(); found = json.loads(eyes.stdout.readline())
            if n < 3: print(f"[tree] {len(found)} in {time.time() - t0:.2f} s", flush=True)
            k = f.width / 1440
            els = [dict(e, n=i, x=round(e["x"] * k), y=round(e["y"] * k), w=max(1, round(e["w"] * k)), h=max(1, round(e["h"] * k))) for i, e in enumerate(found[:290], 1)]
            data = {"table": f"t{n}", "frame_seq": f.seq, "frame": [f.width, f.height], "elements": els}
            if table and els == table["elements"]: data = {"table": table["table"], "frame_seq": f.seq, "frame": [f.width, f.height], "unchanged": True}
            else: n += 1; data["table"] = f"t{n}"; table = data
            loop.call_soon_threadsafe(store.receive, data)
    own = B.Brain.__init__; LIVE = []
    def init(self, **k):
        k["config"].platform = "linux"
        own(self, elements=store, **{a: b for a, b in k.items() if a != "elements"})
        LIVE[:] = [self]
        threading.Thread(target=feed, args=(self.ring, asyncio.get_running_loop()), daemon=True).start()
    B.Brain.__init__ = init
    plain = X.Executor.execute
    async def execute(self, cmd, frame):
        if cmd.verb not in ELEMENT_VERBS: return await plain(self, cmd, frame)
        # As their Mac app does it: the element the planner saw must still be there with the same role, name and place,
        # or else nothing happens and the brain takes a new turn (server/dispatch.py, "stale_target").
        brain = LIVE[0]; t = brain.table or store.latest; el = t.get(cmd.args.get("n", cmd.args.get("id", 0))) if t else None
        same = lambda o: o["role"] == el["role"] and o.get("title") == el.get("title") and all(abs(o[a] - el[a]) < 4 for a in "xywh")
        if el is None or not any(same(o) for o in store.latest.elements.values()):
            print(f"[stale] {cmd.raw[:80]}", flush=True); brain.interrupt("command rejected"); return X.ExecResult(cmd)
        k = 1440 / t.width; x, y = (el["x"] + el["w"] / 2) * k, (el["y"] + el["h"] / 2) * k
        r = await plain(self, Command("click", {"x": round(x * frame.width / 1440), "y": round(y * frame.height / 900)}, cmd.raw, cmd.index), frame)
        if cmd.verb == "el_type" and not r.error:
            if el.get("value"): do("key", "ctrl+a")
            do("type", "--delay", 6, "--", cmd.args["text"])
        r.command = cmd; r.posted_t = self.clock.now(); return r
    X.Executor.execute = execute
from freefall.cli import main
sys.exit(main(sys.argv[1:]))
