// What Joki needs from KWin under Wayland, where only the desktop knows the windows of other apps. KWin runs
// this for as long as Joki runs, and it tells Joki about every change. For Plasma 5 and 6.

const NEW = workspace.windowList !== undefined;

function all() {
    if (NEW)
        return workspace.stackingOrder.slice().reverse();
    return workspace.clientList().slice().sort((a, b) => b.stackingOrder - a.stackingOrder);
}

function isHere(w) {
    if (w.minimized || w.onAllDesktops)
        return !w.minimized;
    return NEW ? w.desktops.some(d => d === workspace.currentDesktop) : w.desktop === workspace.currentDesktop;
}

const box = r => [r.x, r.y, r.width, r.height];

/** Without the shadow that the app draws, and without the title bar that KWin draws. */
function body(w) {
    const a = w.frameGeometry, b = w.bufferGeometry || a;
    const x = Math.max(a.x, b.x), y = Math.max(a.y, b.y);
    return [x, y, Math.min(a.x + a.width, b.x + b.width) - x, Math.min(a.y + a.height, b.y + b.height) - y];
}

const send = (what, text) => callDBus('%NAME%', '/id/zeative/Joki', 'id.zeative.Joki.Listener', what, '%KEY%', text);

let last = '';

function tell() {
    const front = NEW ? workspace.activeWindow : workspace.activeClient;
    const windows = all().filter(w => w && !w.deleted && isHere(w)).map(w => ({
        id: `${w.internalId}`,
        pid: w.pid,
        class: [`${w.resourceName}`, `${w.desktopFileName || w.resourceClass}`],
        title: `${w.caption}`,
        regular: Boolean((w.normalWindow || w.dialog) && !w.popupWindow),
        over: w.transientFor ? `${w.transientFor.internalId}` : '',
        body: body(w),
        outer: box(w.bufferGeometry || w.frameGeometry),
        in_x: Number(w.windowId || 0),
    }));
    const now = JSON.stringify({front: front ? `${front.internalId}` : '', windows});
    if (now === last)
        return;
    last = now;
    send('Told', now);
}

function follow(w) {
    if (!w)
        return;
    for (const change of ['frameGeometryChanged', 'captionChanged', 'minimizedChanged', 'desktopsChanged', 'desktopChanged']) {
        if (w[change] && w[change].connect)
            w[change].connect(tell);
    }
    tell();
}

(NEW ? workspace.windowList() : workspace.clientList()).forEach(follow);
(NEW ? workspace.windowAdded : workspace.clientAdded).connect(follow);
(NEW ? workspace.windowRemoved : workspace.clientRemoved).connect(tell);
(NEW ? workspace.windowActivated : workspace.clientActivated).connect(tell);
if (workspace.stackingOrderChanged)
    workspace.stackingOrderChanged.connect(tell);
workspace.currentDesktopChanged.connect(tell);
tell();

// The mouse can move a thousand times per second, and nobody needs more than thirty of those.
const pause = new QTimer();
pause.interval = 30;
pause.singleShot = true;
let moved = false;

function point() {
    if (pause.active) {
        moved = true;
        return;
    }
    moved = false;
    const p = workspace.cursorPos;
    send('Mouse', `${p.x} ${p.y}`);
    pause.start();
}

pause.timeout.connect(() => moved && point());
workspace.cursorPosChanged.connect(point);
point();

for (const [name, keys] of %KEYS%)
    registerShortcut(`Joki ${name}`, `Joki: ${name}`, keys, () => send('Pressed', name));

// Without Joki there is nothing left to do here, however it has ended.
const look = new QTimer();
look.interval = 5000;
look.timeout.connect(() => callDBus('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'NameHasOwner',
    '%NAME%', here => {
        if (!here)
            callDBus('org.kde.KWin', '/Scripting', 'org.kde.kwin.Scripting', 'unloadScript', 'joki');
    }));
look.start();
