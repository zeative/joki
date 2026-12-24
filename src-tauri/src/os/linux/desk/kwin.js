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

let last = '';

function tell() {
    const front = NEW ? workspace.activeWindow : workspace.activeClient;
    const windows = all().filter(w => w && !w.deleted && isHere(w) && !w.popupWindow).map(w => ({
        id: `${w.internalId}`,
        pid: w.pid,
        class: [`${w.resourceName}`, `${w.desktopFileName || w.resourceClass}`],
        title: `${w.caption}`,
        regular: Boolean(w.normalWindow || w.dialog),
        over: w.transientFor ? `${w.transientFor.internalId}` : '',
        body: box(w.frameGeometry),
        outer: box(w.bufferGeometry || w.frameGeometry),
        in_x: Number(w.windowId || 0),
    }));
    const now = JSON.stringify({front: front ? `${front.internalId}` : '', windows});
    if (now === last)
        return;
    last = now;
    callDBus('%NAME%', '/id/zeative/Joki', 'id.zeative.Joki.Listener', 'Told', '%KEY%', now);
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
