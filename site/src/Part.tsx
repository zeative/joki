import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { t } from "./i18n";

const VERTEX = `
attribute vec3 at, face; attribute float high; uniform mat3 turn; uniform vec2 fit; varying vec3 way; varying float up;
void main() { vec3 p = turn * at; way = turn * face; up = high; float far = 3.6 - p.z; gl_Position = vec4(p.xy * fit * 2.95 / far, -p.z * 0.4, 1.0); }`;
/** Light from the upper left, a weaker one from the right, and a shine like satin. */
const FRAGMENT = `
precision mediump float; uniform vec3 base, top; varying vec3 way; varying float up;
void main() {
  vec3 color = mix(base, top, up);
  vec3 n = normalize(way); float key = max(dot(n, normalize(vec3(-0.5, 0.8, 0.75))), 0.0), fill = max(dot(n, normalize(vec3(0.9, 0.1, 0.4))), 0.0);
  float shine = pow(max(dot(n, normalize(vec3(-0.25, 0.45, 1.0))), 0.0), 40.0);
  gl_FragColor = vec4(color * (0.26 + 0.78 * key + 0.22 * fill) + 0.3 * shine, 1.0);
}`;

/**
 * The corners of all triangles, moved to the middle and made one unit big, from the format of `tools/made.mjs`.
 * `high` is 1 for everything that rises above `raised`: a printer changes the colour of its thread at that height.
 */
export function readMesh(file: ArrayBuffer, raised: number) {
  const view = new DataView(file);
  const [corners, count, step] = [view.getUint32(0, true), view.getUint32(4, true), view.getFloat32(8, true)];
  const ways = new Int16Array(file, 12, corners * 3), triangles = new Uint16Array(file, 12 + corners * 6, count * 3);
  const points = new Float32Array(corners * 3), low = [Infinity, Infinity, Infinity], top = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < points.length; i++) {
    points[i] = ways[i] + (i < 3 ? 0 : points[i - 3]);
    low[i % 3] = Math.min(low[i % 3], points[i]);
    top[i % 3] = Math.max(top[i % 3], points[i]);
  }
  const middle = low.map((l, i) => (l + top[i]) / 2);
  let half = 0;
  for (let i = 0; i < points.length; i += 3) half = Math.max(half, Math.hypot(points[i] - middle[0], points[i + 1] - middle[1], points[i + 2] - middle[2]));
  const at = new Float32Array(count * 9), face = new Float32Array(count * 9), high = new Float32Array(count * 3);
  for (let i = 0, next = 0; i < count; i++) {
    const nine = i * 9;
    for (let k = 0; k < 3; k++) {
      const back = triangles[i * 3 + k], corner = back ? next - back : next++;
      for (let c = 0; c < 3; c++) at[nine + k * 3 + c] = (points[corner * 3 + c] - middle[c]) / half;
      if ((points[corner * 3 + 2] - low[2]) * step > raised) high.fill(1, i * 3, i * 3 + 3);
    }
    const [a, b, c, d, e, f] = [3, 4, 5, 6, 7, 8].map((k) => at[nine + k] - at[nine + (k % 3)]);
    const n = [b * f - c * e, c * d - a * f, a * e - b * d], long = Math.hypot(...n) || 1;
    for (let k = 0; k < 9; k++) face[nine + k] = n[k % 3] / long;
  }
  return { at, face, high };
}

/** Parts stand on their Z axis. `yaw` turns them like on a wheel, `pitch` tilts them to the viewer. */
function turned(yaw: number, pitch: number) {
  const [s, c, u, v] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
  return [c, s * u, -s * v, -s, c * u, -c * v, 0, v, u];
}

type Dye = { base: string; top: string };
/** A real part that can be turned by hand, dyed in the uniform. Drawn directly, without a library. */
export function Part({ src, picture, name, raised, base, top }: { src: string; picture: string; name: string; raised: number } & Dye) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const pose = useRef({ yaw: -0.24, pitch: 0.98 });
  const paint = useRef(() => {});
  const dye = useRef<Dye>({ base, top });
  const [ready, setReady] = useState(false);
  /** Without WebGL there is still a picture of the part. */
  const [flat, setFlat] = useState(false);
  const [touched, setTouched] = useState(false);
  const [degrees, setDegrees] = useState(0);

  useEffect(() => {
    const el = canvas.current!;
    let over = false;
    const build = async () => {
      const gl = el.getContext("webgl", { antialias: true, alpha: true });
      const answer = gl && "DecompressionStream" in window && (await fetch(src).catch(() => undefined));
      if (!gl || !answer || !answer.ok) return setFlat(true);
      const { at, face, high } = readMesh(await new Response(answer.body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer(), raised);
      if (over || !at.length) return;
      const program = gl.createProgram()!;
      for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]] as const) {
        const shader = gl.createShader(kind)!;
        gl.shaderSource(shader, text);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
      }
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return setFlat(true);
      gl.useProgram(program);
      for (const [key, data, size] of [["at", at, 3], ["face", face, 3], ["high", high, 1]] as const) {
        const where = gl.getAttribLocation(program, key);
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(where);
        gl.vertexAttribPointer(where, size, gl.FLOAT, false, 0, 0);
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
        for (const key of ["base", "top"] as const) gl.uniform3fv(uniform(key), [1, 3, 5].map((i) => parseInt(dye.current[key].slice(i, i + 2), 16) / 255));
        gl.drawArrays(gl.TRIANGLES, 0, at.length / 3);
      };
      paint.current();
      setReady(true);
    };
    // The file is only fetched when the part is about to be seen.
    const eye = new IntersectionObserver(([e]) => { if (e.isIntersecting) { eye.disconnect(); void build(); } }, { rootMargin: "300px" });
    eye.observe(el);
    const size = new ResizeObserver(() => paint.current());
    size.observe(el);
    return () => { over = true; eye.disconnect(); size.disconnect(); };
  }, [src]);

  useEffect(() => { dye.current = { base, top }; paint.current(); }, [base, top]);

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
  if (flat) return <img src={picture} alt={name} />;
  return (
    <>
      <noscript><img src={picture} alt={name} /></noscript>
      <canvas
        ref={canvas} data-ready={ready || undefined} tabIndex={ready ? 0 : -1} aria-hidden={!ready}
        role="slider" aria-label={`${name}. ${t("Bisa diputar", "Can be turned")}`} aria-valuemin={0} aria-valuemax={359} aria-valuenow={degrees}
        onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)} onPointerMove={drag} onKeyDown={keys}
      />
      {!touched && <span className="hint" aria-hidden>{t("Geser buat muter", "Drag to turn")}</span>}
    </>
  );
}
