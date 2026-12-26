// Grass, and what stands in it. The ground and the things on it are painted beforehand; here they're cut into blades and
// pieces, and one wind goes through all of them. Everything is drawn far to near, so a cow stands in the grass and not on it.
import { clamp, rnd } from "./paint.js";

const SLICES = 12, GRID = 7;
// d is how near something is: 0 on the crest, 1 at the bottom edge. land() is where on the flat field a point lies, so gusts
// and drifts shrink towards the crest.
const COMMON = `#version 300 es
precision highp float; uniform vec2 size; uniform vec4 hill; uniform float t, gusty; uniform sampler2D dog, nap, soil;
float hash(vec2 q) { q = fract(q * vec2(.1031, .1030)); q += dot(q, q.yx + 33.33); return fract((q.x + q.y) * q.x * 7.13 + q.y * 3.7); }
float noise(vec2 q) { vec2 i = floor(q), f = fract(q); f = f * f * (3. - 2. * f); return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + 1.), f.x), f.y); }
float crest(float x) { float k = (x / size.x - hill.z) / hill.w; return mix(hill.x, hill.y, exp(-k * k)); }
float depth(float y, float x) { float c = crest(x); return clamp((y - c) / (size.y - c), 0., 1.); }
vec2 land(float x, float d) { float far = 1. / (.22 + d); return vec2((x - size.x * .5) * far * .55, 900. * far); }
float gust(vec2 l) { float a = noise(l * vec2(.0016, .0042) + vec2(-t * .17, t * .02)), b = noise(l * vec2(.006, .013) + vec2(-t * .55, a * 2.)); return (smoothstep(.42, .86, a) * (.55 + .75 * b) + (b - .5) * .22) * gusty; }
float cloud(vec2 l, float d) { return smoothstep(.0, .14, d) * smoothstep(.50, .78, noise(l * vec2(.0006, .0016) + vec2(-t * .028, 3.))) * gusty; }
vec4 put(vec2 p) { return vec4(p.x / size.x * 2. - 1., 1. - p.y / size.y * 2., 0, 1); }`;
const EARTH = [`${COMMON}
in vec2 a; out vec2 p; void main() { p = a * size; gl_Position = put(p); }`, `${COMMON}
in vec2 p; out vec4 o; void main() { float in_ = smoothstep(-.7, .7, p.y - crest(p.x) - 1.); if (in_ <= 0.) discard; float d = depth(p.y, p.x); vec2 l = land(p.x, d); vec3 c = texture(soil, p / size).rgb; c = mix(c, c * vec3(1.10, 1.10, 1.02) + .02, clamp(gust(l), 0., 1.) * .5 * (1. - d)); o = vec4(c * (1. - cloud(l, d) * .19 * (1. - d * .5)), 1) * in_; }`];
const BLADES = [`${COMMON}
in vec4 a; uniform float front, tall; uniform vec4 face, hem; out vec3 ink;
void main() {
  float x = (a.x * 1.06 - .03) * size.x, d = a.y, c = crest(x), y = c + (size.y * 1.02 - c) * pow(d, 1.42), n = depth(y, x), far = .16 + n;
  if (hem.a > .5) { y = size.y + 3.; n = .5; }
  vec2 l = land(x, n); float h = tall * mix(.105, 1., pow(n, .92)) * (.55 + .75 * a.z) * (1. + .5 * smoothstep(.55, .8, noise(l * .012))), wide = clamp(h * .10, .85, 5.6); if (hem.a > .5) { h = hem.a * (.45 + .75 * a.z); wide = h * .24; }
  if (front > .5) h *= mix(.95, .58, smoothstep(.1, .5, n)); float side = float(gl_VertexID & 1) * 2. - 1., v = float(gl_VertexID / 2) / 3.;
  float g = gust(l); vec2 b = texture(nap, vec2(x, min(y, size.y - 2.)) / size).rg; float lean = (a.w - .5) * .55 + .10 + g * .85 + sin(t * (1.7 + a.z) + a.w * 40.) * .045 + b.x * 1.25; float squash = 1. - .22 * min(1.6, abs(lean)) - .28 * min(1., length(b));
  vec2 root = vec2(x, y), tip = vec2(lean * h * .72, -h * max(.25, squash));
  if (front > .5) { vec2 k = vec2(1) / size; float under = texture(dog, root * k).r, over = max(max(texture(dog, (root + vec2(0, -h * .3)) * k).r, texture(dog, (root + tip * .62) * k).r), texture(dog, (root + tip) * k).r); if (under > .3 || over < .05 || (abs(x - face.x) < face.z && y < face.y + face.w && y > face.y - face.z)) { gl_Position = vec4(2, 2, 0, 1); return; } }
  vec2 p = root + vec2(tip.x * v * v, tip.y * v) + vec2(side * wide * .5 * (1. - v * v), 1.5 * (1. - v)); gl_Position = put(p); if (hem.a > .5) { ink = hem.rgb; return; }
  float shade = max(texture(dog, (root + vec2(3., -7. - 16. * n)) / size).r, texture(dog, (root + vec2(6., -2. - 7. * n)) / size).r) * step(front, .5);
  vec3 soil_ = texture(soil, vec2(x, min(y, size.y - 2.)) / size).rgb * (1. - cloud(l, n) * .19 * (1. - n * .5)); float lum = dot(soil_, vec3(.3, .6, .1));
  vec3 light = mix(soil_, soil_ * 1.16 + vec3(.13, .13, .05) * smoothstep(.05, .5, lum), .45 + .75 * a.z); light = mix(light, light * 1.10 + vec3(.10, .11, .06) * smoothstep(.05, .5, lum), clamp(g, 0., 1.) * .8 * (1. - n * .5));
  ink = mix(soil_ * mix(.98, .84, min(1., n * 1.6)), light, v * v * .85 + .10) * (1. - shade * .30); ink = mix(ink, ink * vec3(.82, .95, .84), step(.86, a.w) * .7);
}`, `#version 300 es
precision highp float; in vec3 ink; out vec4 o; void main() { o = vec4(ink, 1); }`];
// Flowers a few pixels across. Kinds: 0 a daisy; 2 to 6 wildflowers, which open one after another and come up where the grass is
// brushed; 10 a seed on the wind; 11 a petal off the tree; 12 a glint on the lake.
const FLOWERS = [`${COMMON}
in vec4 b; uniform float front, tall, dpr, since, lamp; uniform vec4 tree, lake; out float kind, face, dim; out vec3 petals; void main() {
  kind = b.w; float big = 0.; petals = vec3(1., 1., .97); dim = 1.; face = b.z * 6.28; gl_PointSize = 1.; gl_Position = vec4(2, 2, 0, 1);
  if (b.w < 7.) {
    bool wild = b.w > 1.5; float x = b.x * size.x, d = b.y, c = crest(x), y = c + (size.y - c) * pow(d, 1.42), n = depth(y, x); vec2 l = land(x, n); float h = tall * mix(.13, 1.05, pow(n, .92)) * (wild ? .42 + .50 * b.z : .85 + .4 * b.z), g = gust(l); vec4 r = texture(nap, vec2(x, y) / size); float lean = .06 + g * .6 + sin(t * 1.6 + b.z * 30.) * .05 + r.x * 1.1;
    vec2 p = vec2(x + lean * h * .7, y - h * (1. - .2 * min(1.6, abs(lean)))); big = wild ? mix(2.3, 10.5, pow(n, .85)) * (.65 + .7 * fract(b.z * 7.3)) : mix(3.8, 17., pow(n, .8)) * (.8 + .5 * b.z);
    if (wild) { float open = smoothstep(0., 1.1, since - 1.2 - 5.5 * fract(b.z * 13.7) - abs(b.x - .74) * 3.), late = step(.70, fract(b.z * 5.1)); open = max(open * (1. - late), smoothstep(.12, .5, r.z)) * (1. + .35 * smoothstep(.2, .9, r.z)); big *= open; float q = b.w - 2.; petals = q < .5 ? vec3(1., 1., .96) : q < 1.5 ? vec3(1., .86, .30) : q < 2.5 ? vec3(1., .64, .73) : q < 3.5 ? vec3(.96, .34, .25) : vec3(.45, .66, .95); }
    petals *= lamp; if (big < .4 || front > .5 && (texture(dog, vec2(x, y) / size).r > .3 || texture(dog, p / size).r < .05)) return; gl_Position = put(p);
  } else if (front > .5) return;
  else if (b.w < 10.5) { float q = fract(t * (.012 + .008 * b.z) + b.x), x = q * 1.2 - .1; big = 3. + 5. * b.z; gl_Position = put(vec2(x * size.x, crest(x * size.x) + (b.y - .55) * size.y * .34 + sin(t * .7 + b.z * 20.) * 16. - sin(q * 3.14) * 40.)); }
  else if (b.w < 11.5) { if (tree.z <= 0.) return; float q = fract(t * (.045 + .03 * b.z) + b.x), s = tree.z; big = (4. + 3.5 * b.y) * s; face = t * (1.2 + b.z * 2.) + b.x * 40.; petals = b.z > .5 ? vec3(1., .78, .84) : vec3(1., .90, .92); dim = smoothstep(0., .08, q) * smoothstep(1., .86, q); gl_Position = put(tree.xy + vec2((b.y - .5) * 150. - q * (260. + 240. * b.z) + sin(t * 1.4 + b.x * 30.) * 14., -90. + b.z * 60. + q * (170. + 90. * b.y)) * s); }
  else { if (lake.z <= 0.) return; big = (10. + 16. * b.y) * lake.w; dim = pow(max(0., sin(t * (.7 + b.z) + b.x * 60.)), 3.); gl_Position = put(vec2(b.x * lake.x, mix(lake.y, lake.z, b.y))); }
  gl_PointSize = big * dpr;
}`, `#version 300 es
precision highp float; in float kind, face, dim; in vec3 petals; out vec4 o; void main() {
  vec2 q = gl_PointCoord * 2. - 1.; float r = length(q), a = atan(q.y, q.x) + face, w = fwidth(r);
  if (kind > 11.5) { float s = smoothstep(1., .7, abs(q.x)) * smoothstep(.11, .05, abs(q.y)) * dim; o = vec4(vec3(1., 1., .96) * s, s); return; }
  if (kind > 10.5) { q = mat2(cos(face), -sin(face), sin(face), cos(face)) * q; float s = smoothstep(1., .85, length(q * vec2(1.05, 1.9))) * dim; o = vec4(petals * s, s); return; }
  if (kind > 9.5) { float s = smoothstep(1., .1, r) * .85; o = vec4(vec3(1., 1., .95) * s, s); return; }
  float small = step(1.5, kind), petal = small > .5 ? .74 + .24 * cos(a * 5.) : .80 + .17 * cos(a * 8.), edge = smoothstep(petal + w, petal - w, r), eye = smoothstep(.34 + w, .34 - w, r) * smoothstep(.34, .20, w); vec3 c = mix(mix(petals * vec3(.90, .93, .90), petals, smoothstep(.3, .75, r)), kind > 2.5 && kind < 3.5 ? vec3(.93, .56, .16) : kind > 4.5 && kind < 5.5 ? vec3(.25, .12, .10) : vec3(.97, .76, .18), eye); o = vec4(c * edge, edge);
}`];
// Anything painted: bent from its foot by the wind, its leaves moving a little on their own, or turned about its pin.
const THINGS = [`${COMMON}
in vec2 a; uniform vec4 at, cut, way; uniform vec2 pin; uniform float near; out vec2 uv; void main() {
  uv = cut.xy + a * cut.zw; vec2 p = (a - pin) * at.zw; float up = max(0., -p.y) / max(1., at.w * pin.y), g = clamp(gust(land(at.x + p.x, near)), -.2, 1.2), s = sin(t * 1.25 + way.z) * .5 + sin(t * 2.7 + way.z * 3.) * .2, bend = (.10 + g + s * (.16 + .3 * max(0., g))) * way.x * pow(up, 1.6);
  p += vec2(bend, abs(bend) * .12) + way.y * (.30 + 1.1 * max(0., g)) * vec2(sin(t * 2.6 + a.x * 11. + a.y * 7. + way.z), cos(t * 2.1 + a.x * 8. - a.y * 9. + way.z)) * up; float c = cos(way.w), q = sin(way.w); gl_Position = put(at.xy + mat2(c, q, -q, c) * p);
}`, `#version 300 es
precision highp float; in vec2 uv; uniform sampler2D art; out vec4 o; void main() { o = texture(art, uv); }`];

/// Paints a list of things once, side by side on one sheet. Each is { size: [w, h], pin: [x, y], paint } in units, `s` pixels each.
export function sheet(list, k) {
  const pad = 3, items = list.map((e, i) => ({ e, i, w: Math.ceil(e.size[0] * e.s * k) + pad * 2, h: Math.ceil(e.size[1] * e.s * k) + pad * 2 })), wide = Math.min(4096, Math.max(512, ...items.map(q => q.w), Math.ceil(Math.sqrt(items.reduce((a, q) => a + q.w * q.h, 0)) * 1.18))); let x = 0, y = 0, row = 0;
  for (const q of [...items].sort((a, b) => b.h - a.h)) { if (x + q.w > wide) { x = 0; y += row; row = 0; } q.x = x; q.y = y; x += q.w; row = Math.max(row, q.h); }
  const c = document.createElement("canvas"); c.width = wide; c.height = y + row; const g = c.getContext("2d"); for (const { e, x, y, w, h } of items) { g.save(); g.beginPath(); g.rect(x, y, w, h); g.clip(); g.translate(x + pad, y + pad); g.scale(e.s * k, e.s * k); g.translate(...e.pin); e.paint(g); g.restore(); }
  return { canvas: c, cuts: items.map(q => ({ cut: [(q.x + pad) / c.width, (q.y + pad) / c.height, (q.w - pad * 2) / c.width, (q.h - pad * 2) / c.height] })) };
}

/// The one that draws. A page has two: one for the top, one shared by the smaller places further down.
export function turf(canvas) {
  const gl = canvas.getContext("webgl2", { antialias: true, alpha: true, premultipliedAlpha: true, powerPreference: "low-power" }); if (!gl) return null;
  const build = ([v, f]) => { const o = gl.createProgram(); for (const [k, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const h = gl.createShader(k); gl.shaderSource(h, s); gl.compileShader(h); if (!gl.getShaderParameter(h, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(h)); gl.attachShader(o, h); } gl.linkProgram(o); const at = {}; return { o, at: n => n in at ? at[n] : at[n] = gl.getUniformLocation(o, n) }; };
  const earth = build(EARTH), blades = build(BLADES), flowers = build(FLOWERS), things = build(THINGS); gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  const texture = (src, mip) => { const x = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, x); for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, mip ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v); if (src) { gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, src); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); if (mip) gl.generateMipmap(gl.TEXTURE_2D); } else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4)); return x; };
  const buffer = (p, name, data, n, div) => { const v = gl.createVertexArray(), b = gl.createBuffer(); gl.bindVertexArray(v); gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW); const at = gl.getAttribLocation(p.o, name); gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, n, gl.FLOAT, false, 0, 0); gl.vertexAttribDivisor(at, div); return { v, b, at }; };
  const page = buffer(earth, "a", new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), 2, 0), cells = []; for (let j = 0; j < GRID; j++) for (let i = 0; i < GRID; i++) for (const [a, b] of [[0, 0], [1, 0], [0, 1], [0, 1], [1, 0], [1, 1]]) cells.push((i + a) / GRID, (j + b) / GRID); const net = buffer(things, "a", new Float32Array(cells), 2, 0), bare = texture(), press = texture();
  const bind = (n, x) => { gl.activeTexture(gl.TEXTURE0 + n); gl.bindTexture(gl.TEXTURE_2D, x); };
  return {
    gl, canvas,
    /// Gets a place ready to draw. spec: W, H, hill, tall, soil (a canvas), art (a sheet), things, count of blades, where(x, y) how
    /// much grass grows there, and flowers [x, d, seed, kind], in any order.
    make(spec) {
      const { W, H, count, where = () => 1, hill, soil, art } = spec, r = rnd(42), crest = x => { const q = (x / W - hill[2]) / hill[3]; return hill[0] + (hill[1] - hill[0]) * Math.exp(-q * q); }, a = [], cuts = [0], cut = [0], air = spec.flowers.filter(f => f[3] > 7), low = spec.flowers.filter(f => f[3] < 7).sort((a, b) => a[1] - b[1]);
      let s = 1; for (let i = 0; i < count; i++) { const x = r(), d = (i + r()) / count, z = r(), w = r(), X = (x * 1.06 - .03) * W, c = crest(X), y = c + (H * 1.02 - c) * d ** 1.42; while (d >= s / SLICES && s < SLICES) { cuts.push(a.length / 4); s++; } if (r() < where(X, y, (y - c) / (H - c))) a.push(x, d, z, w); } while (cuts.length <= SLICES) cuts.push(a.length / 4);
      for (let i = 1; i <= SLICES; i++) { const at = low.findIndex(v => v[1] >= i / SLICES); cut.push(at < 0 ? low.length : at); }
      const stand = spec.things.map((e, i) => { const foot = e.foot ?? e.y, n = clamp((foot - crest(e.x)) / (H - crest(e.x)), 0, 1); return { ...e, foot, cut: art.cuts[e.art ?? i].cut, near: n, slice: e.behind ? -1 : Math.min(SLICES - 1, Math.floor(n ** (1 / 1.42) * SLICES + 1e-6)) }; }).sort((a, b) => a.slice - b.slice || a.foot - b.foot);
      bind(0, null); return { ...spec, stand, cuts, cut, low: low.length, air: air.length, grass: buffer(blades, "a", new Float32Array(a), 4, 1), bloom: buffer(flowers, "b", new Float32Array([...low, ...air].flat()), 4, 0), ground: texture(soil), sheet: texture(art.canvas, true) };
    },
    free(s) { for (const q of [s.grass, s.bloom]) { gl.deleteBuffer(q.b); gl.deleteVertexArray(q.v); } gl.deleteTexture(s.ground); gl.deleteTexture(s.sheet); },
    /// Draws place `s`. now: k pixels to a pixel, t, since, front, face, and for a place with a dog in it, mask and nap.
    draw(s, { k, t, since = 99, front = 0, face = [-1e4, 0, 0, 0], mask, nap, hem, gusty = 1, sky }) {
      const { W, H } = s; gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT);
      if (mask) { bind(0, bare); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, mask); } else bind(0, press.none ??= texture()); if (nap) { bind(1, press); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, nap.cols, nap.rows, 0, gl.RGBA, gl.FLOAT, nap.data); } else bind(1, press.none ??= texture()); bind(2, s.ground); bind(3, s.sheet);
      const use = p => { gl.useProgram(p.o); gl.uniform2f(p.at("size"), W, H); gl.uniform4f(p.at("hill"), ...s.hill); gl.uniform1f(p.at("t"), t); gl.uniform1f(p.at("gusty"), gusty); gl.uniform1i(p.at("dog"), 0); gl.uniform1i(p.at("nap"), 1); gl.uniform1i(p.at("soil"), 2); gl.uniform1i(p.at("art"), 3); gl.uniform1f(p.at("front"), front); gl.uniform1f(p.at("tall"), s.tall); gl.uniform1f(p.at("dpr"), k); gl.uniform4f(p.at("face"), ...face); };
      const thing = e => { gl.uniform4f(things.at("at"), e.x, e.y, e.w, e.h); gl.uniform4f(things.at("cut"), ...e.cut); gl.uniform2f(things.at("pin"), ...e.pin); gl.uniform4f(things.at("way"), e.sway ?? 0, e.leaf ?? 0, e.phase ?? 0, e.turn ? e.turn(t) * gusty : 0); gl.uniform1f(things.at("near"), e.near); gl.drawArrays(gl.TRIANGLES, 0, GRID * GRID * 6); };
      use(flowers); gl.uniform1f(flowers.at("since"), since); gl.uniform1f(flowers.at("lamp"), s.lamp ?? 1); gl.uniform4f(flowers.at("tree"), ...(s.petals ?? [0, 0, 0, 0])); gl.uniform4f(flowers.at("lake"), ...(s.lake ?? [0, 0, 0, 0])); use(blades); gl.uniform4f(blades.at("hem"), 0, 0, 0, 0);
      if (!front) { if (s.glints) { gl.useProgram(flowers.o); gl.bindVertexArray(s.bloom.v); gl.drawArrays(gl.POINTS, s.low + s.air - s.glints, s.glints); } use(things); gl.bindVertexArray(net.v); for (const e of s.stand) if (e.slice < 0) thing(e); use(earth); gl.bindVertexArray(page.v); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4); }
      gl.bindBuffer(gl.ARRAY_BUFFER, s.grass.b);
      for (let i = 0, e = s.stand.findIndex(q => q.slice >= 0); i < SLICES; i++) {
        if (!front && e >= 0 && s.stand[e]?.slice === i) { gl.useProgram(things.o); gl.bindVertexArray(net.v); for (; s.stand[e]?.slice === i; e++) thing(s.stand[e]); }
        const a = s.cuts[i], n = s.cuts[i + 1] - a, m = s.cut[i + 1] - s.cut[i]; if (n) { gl.useProgram(blades.o); gl.bindVertexArray(s.grass.v); gl.vertexAttribPointer(s.grass.at, 4, gl.FLOAT, false, 0, a * 16); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 8, n); } if (m) { gl.useProgram(flowers.o); gl.bindVertexArray(s.bloom.v); gl.drawArrays(gl.POINTS, s.cut[i], m); }
      }
      if (!front && s.air) { gl.useProgram(flowers.o); gl.bindVertexArray(s.bloom.v); gl.drawArrays(gl.POINTS, s.low, s.air - (s.glints ?? 0)); }
      if (hem) { gl.useProgram(blades.o); gl.uniform4f(blades.at("hem"), ...hem); gl.bindVertexArray(s.grass.v); gl.vertexAttribPointer(s.grass.at, 4, gl.FLOAT, false, 0, 0); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 8, Math.min(s.cuts[SLICES], Math.round(W / 1.6))); }
    },
  };
}
