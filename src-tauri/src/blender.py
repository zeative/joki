# A small bridge inside Blender. It accepts connections only from this computer, and only from whoever
# knows the code.
import bpy, io, json, os, queue, secrets, socket, sys, threading, traceback
from contextlib import redirect_stdout

# Joki's own folder, the same as `os::about::data`.
FOLDER = {
    "darwin": "~/Library/Application Support",
    "win32": os.environ.get("APPDATA", "~"),
}.get(sys.platform, os.environ.get("XDG_DATA_HOME", "~/.local/share"))
WHERE = os.environ.get("JOKI_BRIDGE") or os.path.expanduser(FOLDER + "/id.zeative.joki/blender.json")
token, jobs = secrets.token_hex(16), queue.Queue()


def serve(server):
    while True:
        conn, _ = server.accept()
        threading.Thread(target=talk, args=(conn,), daemon=True).start()


def talk(conn):
    with conn:
        data = b""
        while not data.endswith(b"\0"):
            part = conn.recv(65536)
            if not part:
                return
            data += part
        ask = json.loads(data[:-1])
        if ask.get("token") != token:
            return
        done = queue.Queue()
        jobs.put((ask["code"], done))
        conn.sendall(json.dumps(done.get()).encode() + b"\0")


SOLID = {"MESH", "CURVE", "FONT", "SURFACE", "META", "VOLUME", "POINTCLOUD"}
# New objects that still have to appear, and the reply that goes out once they are all there.
arriving, last = [], []
staged = set()


def views():
    for window in bpy.context.window_manager.windows:
        for area in window.screen.areas:
            if area.type == "VIEW_3D":
                yield window, area, area.spaces.active


def stage():
    """Show the picture instead of grey shapes. Only once, so the user can choose another view."""
    camera = bpy.context.scene.camera
    for window, area, space in views():
        if "light" not in staged:
            if space.shading.type in {"SOLID", "WIREFRAME"}:
                space.shading.type = "MATERIAL"
            space.shading.use_scene_lights = space.shading.use_scene_world = True
            space.overlay.show_overlays = space.show_gizmo = False
        if camera and "camera" not in staged:
            space.region_3d.view_perspective = "CAMERA"
            region = next(r for r in area.regions if r.type == "WINDOW")
            with bpy.context.temp_override(window=window, area=area, region=region):
                bpy.ops.view3d.view_center_camera()
    staged.add("light")
    if camera:
        staged.add("camera")


def hide(names, state):
    layer = bpy.context.view_layer
    for name in names:
        if name in layer.objects:
            layer.objects[name].hide_set(state)


def work():
    # Blender may only be touched from its main thread.
    if arriving:
        # The user sees the scene being built, in at most a second and a half.
        some = max(1, last[0] // 35)
        hide(arriving[:some], False)
        del arriving[:some]
        if arriving:
            return 0.04
        last[1].put(last[2])
        return 0.01
    try:
        code, done = jobs.get_nowait()
    except queue.Empty:
        return 0.05
    out, box = io.StringIO(), {"bpy": bpy, "result": None}
    before = {o.name for o in bpy.data.objects}
    try:
        bpy.ops.ed.undo_push(message="Joki")
    except RuntimeError:
        pass
    try:
        with redirect_stdout(out):
            exec(compile(code, "<joki>", "exec"), box)
        reply = {"ok": True, "result": repr(box.get("result"))[:20000], "out": out.getvalue()[-8000:]}
    except BaseException:
        reply = {"ok": False, "error": traceback.format_exc()[-3000:], "out": out.getvalue()[-4000:]}
    try:
        new = [o.name for o in bpy.data.objects if o.name not in before and o.type in SOLID and o.visible_get()]
        if new:
            stage()
        if len(new) > 1:
            hide(new, True)
            arriving[:], last[:] = new, [len(new), done, reply]
            return 0.01
    except Exception:
        # How it looks never gets in the way of the work.
        hide(arriving, False)
        arriving.clear()
    done.put(reply)
    return 0.01


server = socket.create_server(("127.0.0.1", 0))
os.makedirs(os.path.dirname(WHERE), exist_ok=True)
with open(os.open(WHERE, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
    json.dump({"port": server.getsockname()[1], "token": token, "pid": os.getpid()}, f)
bpy.context.preferences.view.show_splash = False
threading.Thread(target=serve, args=(server,), daemon=True).start()
bpy.app.timers.register(work, persistent=True)
