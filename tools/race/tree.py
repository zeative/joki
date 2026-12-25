"""What can be pressed in the window in front, read from the browser itself: the same names, values and places its accessibility has."""
import json, sys, urllib.request
from websockets.sync.client import connect
JS = r"""(() => { if (!document.hasFocus()) return null; const out = [];
const ROLE = {A: 'link', BUTTON: 'button', SELECT: 'combobox', TEXTAREA: 'field'};
const dx = window.screenX + (window.outerWidth - window.innerWidth) / 2, dy = window.screenY + (window.outerHeight - window.innerHeight) - (window.outerWidth - window.innerWidth) / 2;
const go = (root, ox, oy) => { for (const e of root.querySelectorAll('*')) {
  if (e.shadowRoot) go(e.shadowRoot, ox, oy);
  if (e.tagName === 'IFRAME') { try { const r = e.getBoundingClientRect(); go(e.contentDocument, ox + r.x, oy + r.y); } catch (_) {} continue; }
  const a = e.getAttribute('role'); let role = ROLE[e.tagName] || ({button: 'button', link: 'link', checkbox: 'checkbox', radio: 'radio', tab: 'tab', menuitem: 'menuitem', option: 'menuitem', slider: 'slider', textbox: 'field', combobox: 'combobox', switch: 'checkbox'})[a];
  if (e.tagName === 'INPUT') role = ({checkbox: 'checkbox', radio: 'radio', range: 'slider', button: 'button', submit: 'button', password: 'password', hidden: ''})[e.type] ?? 'field';
  if (e.isContentEditable && !role) role = 'field';
  const own = [...e.childNodes].filter(n => n.nodeType === 3).map(n => n.data).join(' ').trim();
  if (!role && own) role = /^H[1-6]$/.test(e.tagName) ? 'heading' : e.tagName === 'TD' || e.tagName === 'TH' ? 'cell' : 'text';
  if (!role) continue;
  const r = e.getBoundingClientRect(); if (r.width < 2 || r.height < 2) continue;
  const v = (e.ownerDocument.defaultView), cx = r.x + r.width / 2, cy = r.y + r.height / 2;
  if (cx < 0 || cy < 0 || cx >= v.innerWidth || cy >= v.innerHeight || !e.checkVisibility({visibilityProperty: true, opacityProperty: true})) continue;
  const el = {role, x: r.x + ox, y: r.y + oy, w: r.width, h: r.height, enabled: !e.disabled};
  el.title = (e.getAttribute('aria-label') || (e.labels && e.labels[0] && e.labels[0].innerText) || (role === 'text' || role === 'cell' ? own : e.innerText) || e.title || e.placeholder || '').trim().slice(0, 150);
  if (e.placeholder) el.placeholder = e.placeholder;
  if (e.type === 'checkbox' || e.type === 'radio') el.value = e.checked ? '1' : '0'; else if (e.tagName === 'SELECT') el.value = e.selectedOptions[0]?.text || ''; else if ('value' in e && role !== 'button') el.value = String(e.value);
  out.push(el); } };
go(document, dx, dy); return out.sort((a, b) => ['text', 'heading', 'cell'].includes(a.role) - ['text', 'heading', 'cell'].includes(b.role)).slice(0, 290); })()"""
lines = {}
for _ in sys.stdin:
    found = []
    try:
        for t in json.load(urllib.request.urlopen("http://127.0.0.1:9222/json", timeout=2)):
            if t["type"] != "page": continue
            w = lines.get(t["id"]) or lines.setdefault(t["id"], connect(t["webSocketDebuggerUrl"], max_size=None))
            w.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": JS, "returnByValue": True}}))
            r = json.loads(w.recv(timeout=3))["result"]["result"].get("value")
            if r: found = r
    except Exception as e: print("tree:", repr(e), file=sys.stderr, flush=True); lines.clear()
    print(json.dumps([dict(e, **{k: round(e[k]) for k in "xywh"}) for e in found]), flush=True)
