// The page is a tennis ball. Its felt moves in the wind, stays brushed for a moment where something passed, and the ball's
// one long line rolls behind every section. Drawn over the sections' own colours, so without WebGL those are what's left.
const CELL = 14, SEAM = 260, MOST = 8;
// How the ball lies when the page opens: its line clear of the headline.
const START = [[-.9389, -.2945, -.178], [.339, -.8807, -.3309], [-.0593, -.371, .9267]];
const QUAD = `#version 300 es
in vec2 a; uniform vec2 size; uniform float top; out vec2 p; void main() { p = vec2(a.x * size.x, top + a.y * size.y); gl_Position = vec4(a.x * 2. - 1., 1. - a.y * 2., 0, 1); }`;
const LINE = QUAD.replace("p = vec2(a.x * size.x, top + a.y * size.y); gl_Position = vec4(a.x * 2. - 1., 1. - a.y * 2., 0, 1);", "p = a; gl_Position = vec4(a.x / size.x * 2. - 1., 1. - (a.y - top) / size.y * 2., 0, 1);");
const BANDS = `#version 300 es
precision highp float; in vec2 p; out vec4 o; uniform float ends[${MOST}]; uniform vec3 light[${MOST}], dark[${MOST}], line[${MOST}]; uniform vec2 much[${MOST}]; uniform vec4 flood;
int band() { for (int i = 0; i < ${MOST - 1}; i++) if (p.y < ends[i]) return i == int(flood.w) && distance(p, flood.xy) < flood.z ? ${MOST - 1} : i; return -1; }`;
const DRAW = `${BANDS} void main() { int b = band(); if (b < 0) discard; o = vec4(line[b], 1); }`;
const FELT = `${BANDS}
uniform sampler2D tile, nap; uniform vec2 cells; uniform float t, push;
float hash(vec2 q) { return fract(sin(dot(q, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 q) { vec2 i = floor(q), f = fract(q); f = f * f * (3. - 2. * f); return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y); }
void main() {
  int b = band(); if (b < 0) discard;
  vec2 q = vec2(p.x * .94 + p.y * .34, p.y * .94 - p.x * .34);
  float slow = noise(q * vec2(.0019, .0042) + vec2(-t * .26, t * .05)), quick = noise(q * vec2(.0065, .017) + vec2(-t * .95, slow * 2.));
  float wind = (slow - .5) * 1.7 + (quick - .5) * .9 * smoothstep(.3, .75, slow), curl = noise(p * .011) * 6.3;
  vec2 brush = texture(nap, p / ${CELL}. / cells).rg + vec2(0, push), lay = vec2(.55, .2) + vec2(cos(curl), sin(curl)) * .34 + vec2(1, .3) * wind * .9 + brush * 1.7, dir = lay / max(length(lay), .05);
  // One hair is the grain smeared along the way the felt lies here.
  float hair = 0.; for (int i = -7; i <= 7; i++) hair += texture(tile, (p + dir * float(i) * 1.5) / 340.).r * (1. - abs(float(i)) / 8.); hair = clamp((hair / 8. - .5) * 3.6, -1., 1.);
  float shade = wind * .62 + dot(brush, vec2(.5, -.9)) * .85, lit = shade + hair * (.34 + min(.5, abs(shade)) * .9);
  float a = smoothstep(.1, 1.05, abs(lit)) * (lit > 0. ? much[b].x : much[b].y); o = vec4((lit > 0. ? light[b] : dark[b]) * a, a);
}`;

const rgb = h => [1, 3, 5].map(i => parseInt(h.trim().slice(i, i + 2), 16) / 255), blend = (a, b, k) => a.map((v, i) => v + (b[i] - v) * k), WHITE = [1, 1, 1];
/// The colours a section's felt takes leaning to the light and away from it, and its stretch of the line.
export function cloth(kind, on, dog) {
  const bg = rgb(on), ink = rgb(dog);
  if (kind === "fir") return { light: rgb("#2C5C3C"), dark: rgb("#0B1E12"), line: rgb("#24502F"), much: [.9, .9] };
  if (kind === "pale") return { light: WHITE, dark: blend(bg, ink, .13), line: blend(bg, rgb("#DDEB3C"), .42), much: [.9, .75] };
  return { light: blend(bg, WHITE, .62), dark: blend(bg, ink, .22), line: blend(bg, WHITE, .86), much: [.8, .72] };
}

export function ground(canvas, still) {
  const gl = canvas.getContext("webgl2", { antialias: true, alpha: true, premultipliedAlpha: true, powerPreference: "low-power" }); if (!gl) return null;
  const build = (v, f) => { const o = gl.createProgram(); for (const [k, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const h = gl.createShader(k); gl.shaderSource(h, s); gl.compileShader(h); if (!gl.getShaderParameter(h, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(h)); gl.attachShader(o, h); } gl.bindAttribLocation(o, 0, "a"); gl.linkProgram(o); const at = {}; return { o, at: n => n in at ? at[n] : at[n] = gl.getUniformLocation(o, n) }; };
  const felt = build(QUAD, FELT), seam = build(LINE, DRAW), quad = gl.createBuffer(), strip = gl.createBuffer(), hair = gl.createTexture(), nap = gl.createTexture();
  gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, hair); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1); gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, 256, 256, 0, gl.RED, gl.UNSIGNED_BYTE, Uint8Array.from({ length: 65536 }, () => Math.random() * 256)); gl.generateMipmap(gl.TEXTURE_2D); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);

  // The line of a tennis ball, as points on a sphere, and the turn the ball has made so far.
  const curve = Array.from({ length: SEAM }, (_, i) => { const t = i / SEAM * Math.PI * 2; return [.75 * Math.cos(t) + .25 * Math.cos(3 * t), .75 * Math.sin(t) - .25 * Math.sin(3 * t), .866 * Math.sin(2 * t)]; });
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]], unit = a => { const l = Math.hypot(...a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
  const side = curve.map((c, i) => unit(cross(unit(curve[(i + 1) % SEAM].map((v, k) => v - curve[(i + SEAM - 1) % SEAM][k])), c)));
  let m = START; const roll = (axis, a) => { const [x, y, z] = axis, c = Math.cos(a), s = Math.sin(a), d = 1 - c, r = [[c + x * x * d, x * y * d - z * s, x * z * d + y * s], [y * x * d + z * s, c + y * y * d, y * z * d - x * s], [z * x * d - y * s, z * y * d + x * s, c + z * z * d]]; m = r.map(u => [0, 1, 2].map(k => u[0] * m[0][k] + u[1] * m[1][k] + u[2] * m[2][k])); };
  const turned = p => [m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2], m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2], m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2]];
  const verts = new Float32Array(SEAM * 12), IDLE = unit([.35, 1, .2]);

  let W = 0, V = 0, H = 0, page = 0, R = 1, wide = 1, cols = 1, rows = 1, brush = new Float32Array(2), first = 0, time = 0, push = 0, seen = 0, live = 0, last = 0, raf = 0, bands = [], flood = null;
  const fit = o => {
    ({ W, V, page, bands } = o); H = Math.min(page, Math.ceil(V * 1.4)); R = Math.hypot(W, V) * .74; wide = Math.max(9, Math.min(20, W * .0125)); const k = Math.min(devicePixelRatio || 1, 1.5);
    canvas.width = W * k; canvas.height = H * k; canvas.style.width = `${W}px`; canvas.style.height = `${H}px`; gl.viewport(0, 0, canvas.width, canvas.height); cols = Math.ceil(W / CELL) + 1; rows = Math.ceil(H / CELL) + 3; brush = new Float32Array(cols * rows * 2);
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, nap); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG16F, cols, rows, 0, gl.RG, gl.FLOAT, null); for (const q of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, q, gl.LINEAR); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); first = Math.floor(scrollY / CELL); paint();
  };
  const row = r => ((r % rows) + rows) % rows;
  /// Combs the felt around (x, y) the way (vx, vy) is going, in pixels a second.
  const comb = (x, y, vx, vy, r) => {
    const v = Math.hypot(vx, vy); if (v < 20 || still) return; const k = Math.min(1, v / 900) / v, x0 = Math.max(0, Math.floor((x - r) / CELL)), x1 = Math.min(cols - 1, Math.ceil((x + r) / CELL)), y0 = Math.max(first, Math.floor((y - r) / CELL)), y1 = Math.min(first + rows - 1, Math.ceil((y + r) / CELL));
    for (let j = y0; j <= y1; j++) for (let i = x0; i <= x1; i++) { const d = ((i + .5) * CELL - x) ** 2 + ((j + .5) * CELL - y) ** 2, w = Math.exp(-d / (r * r * .32)) * .5; if (w < .02) continue; const q = (row(j) * cols + i) * 2; brush[q] += (vx * k * 1.25 - brush[q]) * w; brush[q + 1] += (vy * k * 1.25 - brush[q + 1]) * w; }
    live = performance.now() + 2600;
  };
  const paint = () => {
    if (!bands.length || bands[0].hidden && scrollY + V <= bands[0].to) return; const y = scrollY, off = Math.max(0, Math.min(page - H, Math.round(y - (H - V) / 2))), top = Math.floor(off / CELL) - 1; canvas.style.transform = `translateY(${off}px)`;
    if (Math.abs(top - first) >= rows) brush.fill(0); else for (let r = first; r !== top; r += Math.sign(top - first)) { const q = row(top > first ? r + rows : r - 1) * cols * 2; brush.fill(0, q, q + cols * 2); } first = top;
    const cx = W / 2, cy = y + V / 2; let n = 0; const pts = curve.map((c, i) => { const a = turned(c), s = turned(side[i]), w = wide / R; return [cx + (a[0] - s[0] * w) * R, cy + (a[1] - s[1] * w) * R, cx + (a[0] + s[0] * w) * R, cy + (a[1] + s[1] * w) * R, a[2]]; });
    for (let i = 0; i < SEAM; i++) { const a = pts[i], b = pts[(i + 1) % SEAM]; if (a[4] < .02 || b[4] < .02) continue; verts.set([a[0], a[1], a[2], a[3], b[0], b[1], b[0], b[1], a[2], a[3], b[2], b[3]], n); n += 12; }
    gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
    const all = [...bands]; while (all.length < MOST) all.push(all.at(-1)); if (flood) all[MOST - 1] = flood.band; const flat = k => new Float32Array(all.flatMap(b => b[k]));
    for (const s of [seam, felt]) {
      gl.useProgram(s.o); gl.uniform2f(s.at("size"), W, H); gl.uniform1f(s.at("top"), off); gl.uniform1fv(s.at("ends"), flat("to")); for (const k of ["light", "dark", "line"]) gl.uniform3fv(s.at(k), flat(k)); gl.uniform2fv(s.at("much"), flat("much")); gl.uniform4f(s.at("flood"), flood?.x ?? 0, flood?.y ?? 0, flood?.r ?? 0, flood?.i ?? -1);
      if (s === seam) { gl.bindBuffer(gl.ARRAY_BUFFER, strip); gl.bufferData(gl.ARRAY_BUFFER, verts, gl.DYNAMIC_DRAW); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0); gl.drawArrays(gl.TRIANGLES, 0, n / 2); continue; }
      gl.uniform1i(s.at("tile"), 0); gl.uniform1i(s.at("nap"), 1); gl.uniform2f(s.at("cells"), cols, rows); gl.uniform1f(s.at("t"), time); gl.uniform1f(s.at("push"), push);
      gl.activeTexture(gl.TEXTURE1); gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, cols, rows, gl.RG, gl.FLOAT, brush); gl.bindBuffer(gl.ARRAY_BUFFER, quad); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
  };
  // Every frame while something is passing, every other one when it's only the wind, and none in a hidden tab or once
  // nobody has touched the page for a while. A light app's page shouldn't keep a graphics card warm.
  const REST = 40_000; let used = performance.now(); for (const k of ["pointermove", "pointerdown", "scroll", "keydown"]) addEventListener(k, () => { used = performance.now(); if (!raf) go(); }, { passive: true });
  const frame = now => {
    if (now - used > REST && now > live) { raf = 0; return; } raf = requestAnimationFrame(frame); const moved = scrollY - seen; if (!moved && now > live && !flood && now - last < 30) return;
    const dt = Math.min(.05, (now - last) / 1000); last = now; seen = scrollY; time += dt; const keep = Math.exp(-dt * 1.15); for (let i = 0; i < brush.length; i++) brush[i] *= keep;
    push += (Math.max(-.7, Math.min(.7, -moved / Math.max(dt, .008) / 4200)) - push) * (1 - Math.exp(-dt * 7)); if (moved) { roll([1, 0, 0], Math.max(-.6, Math.min(.6, moved * .8 / R))); live = now + 700; } roll(IDLE, dt * .035); paint();
  };
  const go = () => { cancelAnimationFrame(raf); if (still || document.hidden) return; last = performance.now(); raf = requestAnimationFrame(frame); };
  document.addEventListener("visibilitychange", go); if (still) addEventListener("scroll", () => requestAnimationFrame(paint), { passive: true });
  canvas.addEventListener("webglcontextlost", () => { cancelAnimationFrame(raf); canvas.remove(); document.documentElement.classList.remove("gl"); }); document.documentElement.classList.add("gl"); seen = scrollY; go();
  return { fit, comb, paint, flood: f => { flood = f; } };
}
