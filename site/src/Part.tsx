import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { t } from "./i18n";

const VERTEX = `
attribute vec3 at, face; uniform mat3 turn; uniform vec2 fit; varying vec3 way;
void main() { vec3 p = turn * at; way = turn * face; float far = 3.6 - p.z; gl_Position = vec4(p.xy * fit * 3.2 / far, -p.z * 0.4, 1.0); }`;
/** Light from the upper left, a weaker one from the right, and a shine like satin. */
const FRAGMENT = `
precision mediump float; uniform vec3 color; varying vec3 way;
void main() {
  vec3 n = normalize(way); float key = max(dot(n, normalize(vec3(-0.5, 0.8, 0.75))), 0.0), fill = max(dot(n, normalize(vec3(0.9, 0.1, 0.4))), 0.0);
  float shine = pow(max(dot(n, normalize(vec3(-0.25, 0.45, 1.0))), 0.0), 40.0);
  gl_FragColor = vec4(color * (0.26 + 0.78 * key + 0.22 * fill) + 0.3 * shine, 1.0);
}`;

/** The corners of all triangles, moved to the middle and made one unit big. Reads both kinds of STL. */
export function readStl(file: ArrayBuffer) {
  const view = new DataView(file);
  const count = file.byteLength > 84 ? view.getUint32(80, true) : 0;
  let at: Float32Array;
  if (file.byteLength === 84 + count * 50) {
    at = new Float32Array(count * 9);
    for (let i = 0; i < count; i++) for (let k = 0; k < 9; k++) at[i * 9 + k] = view.getFloat32(84 + i * 50 + 12 + k * 4, true);
  } else {
    at = new Float32Array([...new TextDecoder().decode(file).matchAll(/vertex\s+(\S+)\s+(\S+)\s+(\S+)/g)].flatMap(([, x, y, z]) => [+x, +y, +z]));
  }
  const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
  at.forEach((v, i) => { low[i % 3] = Math.min(low[i % 3], v); high[i % 3] = Math.max(high[i % 3], v); });
  const half = Math.hypot(...high.map((h, i) => h - low[i])) / 2;
  const face = new Float32Array(at.length);
  for (let i = 0; i < at.length; i++) at[i] = (at[i] - (low[i % 3] + high[i % 3]) / 2) / half;
  for (let i = 0; i < at.length; i += 9) {
    const [a, b, c, d, e, f] = [3, 4, 5, 6, 7, 8].map((k) => at[i + k] - at[i + (k % 3)]);
    const n = [b * f - c * e, c * d - a * f, a * e - b * d], long = Math.hypot(...n) || 1;
    for (let k = 0; k < 9; k++) face[i + k] = n[k % 3] / long;
  }
  return { at, face };
}

/** Parts stand on their Z axis. `yaw` turns them like on a wheel, `pitch` tilts them to the viewer. */
function turned(yaw: number, pitch: number) {
  const [s, c, u, v] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
  return [c, s * u, -s * v, -s, c * u, -c * v, 0, v, u];
}

/** A real STL file that can be turned by hand, dyed in the uniform. Drawn directly, without a library. */
export function Part({ src, name, color, onReady }: { src: string; name: string; color: string; onReady: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const pose = useRef({ yaw: -0.6, pitch: 0.5 });
  const paint = useRef(() => {});
  const dye = useRef(color);
  const [ready, setReady] = useState(false);
  const [touched, setTouched] = useState(false);
  const [degrees, setDegrees] = useState(0);

  useEffect(() => {
    const el = canvas.current!;
    let over = false;
    const build = async () => {
      const gl = el.getContext("webgl", { antialias: true, alpha: true });
      const answer = gl && (await fetch(src).catch(() => undefined));
      if (!gl || !answer?.ok) return;
      const { at, face } = readStl(await answer.arrayBuffer());
      if (over || !at.length) return;
      const program = gl.createProgram()!;
      for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
        const shader = gl.createShader(kind)!;
        gl.shaderSource(shader, text);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
      }
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
      gl.useProgram(program);
      for (const [key, data] of [["at", at], ["face", face]] as const) {
        const where = gl.getAttribLocation(program, key);
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(where);
        gl.vertexAttribPointer(where, 3, gl.FLOAT, false, 0, 0);
      }
      gl.enable(gl.DEPTH_TEST);
      const uniform = (key: string) => gl.getUniformLocation(program, key);
      paint.current = () => {
        const { clientWidth: w, clientHeight: h } = el, k = Math.min(2, devicePixelRatio);
        if (el.width !== w * k || el.height !== h * k) [el.width, el.height] = [w * k, h * k];
        gl.viewport(0, 0, el.width, el.height);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        const short = Math.min(w, h);
        gl.uniform2f(uniform("fit"), short / w, short / h);
        gl.uniformMatrix3fv(uniform("turn"), false, turned(pose.current.yaw, pose.current.pitch));
        gl.uniform3fv(uniform("color"), [1, 3, 5].map((i) => parseInt(dye.current.slice(i, i + 2), 16) / 255));
        gl.drawArrays(gl.TRIANGLES, 0, at.length / 3);
      };
      paint.current();
      setReady(true);
      onReady();
    };
    // The file is only fetched when the part is about to be seen.
    const eye = new IntersectionObserver(([e]) => { if (e.isIntersecting) { eye.disconnect(); void build(); } }, { rootMargin: "300px" });
    eye.observe(el);
    const size = new ResizeObserver(() => paint.current());
    size.observe(el);
    return () => { over = true; eye.disconnect(); size.disconnect(); };
  }, [src]);

  useEffect(() => { dye.current = color; paint.current(); }, [color]);

  const turn = (dx: number, dy: number) => {
    const { yaw, pitch } = pose.current;
    pose.current = { yaw: yaw + dx, pitch: Math.min(1.5, Math.max(-1.5, pitch + dy)) };
    setTouched(true);
    setDegrees(((Math.round((pose.current.yaw * 180) / Math.PI) % 360) + 360) % 360);
    requestAnimationFrame(paint.current);
  };
  const drag = (e: PointerEvent) => { if (e.buttons) turn(e.movementX * 0.011, e.movementY * 0.011); };
  const keys = (e: KeyboardEvent) => {
    const by = { ArrowLeft: [-0.2, 0], ArrowRight: [0.2, 0], ArrowUp: [0, -0.2], ArrowDown: [0, 0.2] }[e.key];
    if (!by) return;
    e.preventDefault();
    turn(by[0], by[1]);
  };
  return (
    <>
      <canvas
        ref={canvas} data-ready={ready || undefined} tabIndex={ready ? 0 : -1} aria-hidden={!ready}
        role="slider" aria-label={`${name}. ${t("Bisa diputar", "Can be turned")}`} aria-valuemin={0} aria-valuemax={359} aria-valuenow={degrees}
        onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)} onPointerMove={drag} onKeyDown={keys}
      />
      {ready && !touched && <span className="hint" aria-hidden>{t("Geser buat muter", "Drag to turn")}</span>}
    </>
  );
}
