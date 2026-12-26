// The waffle iron as a real object: enamel shells on a hinge, steel plates, a waffle for a tongue.
import * as THREE from "three";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";

const R = 1.6;
// A small photo studio: one big softbox overhead, a strip to the left, a low fill, dark elsewhere.
function studio(dark) {
  const s = new THREE.Scene(); s.background = new THREE.Color(dark ? "#2b2d33" : "#8d9099");
  const box = (w, h, at, k) => { const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(k, k, k), side: THREE.DoubleSide })); m.position.set(...at); m.lookAt(0, 0, 0); s.add(m); };
  box(7, 4, [-3, 8, 3], 9); box(1.6, 7, [-9, 2, 3], 5); box(8, 3, [7, 1, 6], 1.3); return s;
}
function shell(mat, steel, handle) {
  const g = new THREE.Group(), p = [[0, -1.02], [.9, -1.02]];
  for (let i = 0; i <= 18; i++) { const t = i / 18 * Math.PI / 2; p.push([.9 + .7 * Math.sin(t), -.32 - .7 * Math.cos(t)]); }
  for (let i = 0; i <= 8; i++) { const t = i / 8 * Math.PI / 2; p.push([R - .07 + .07 * Math.cos(t), -.07 + .07 * Math.sin(t)]); }
  p.push([1.38, 0], [1.34, -.05], [0, -.05]);
  g.add(new THREE.Mesh(new THREE.LatheGeometry(p.map(a => new THREE.Vector2(...a)), 128), mat));
  const tooth = new RoundedBoxGeometry(.27, .2, .27, 4, .06);
  for (let x = -3; x <= 3; x++) for (let z = -3; z <= 3; z++) if (Math.hypot(x, z) < 3.3) { const m = new THREE.Mesh(tooth, steel); m.position.set(x * .37, .0, z * .37); g.add(m); }
  if (handle) { const arm = new THREE.Mesh(new THREE.CapsuleGeometry(.17, .62, 12, 32), mat);
  arm.rotation.z = Math.PI / 2; arm.position.set(1.86, -.2, 0); g.add(arm); }
  g.traverse(m => { m.castShadow = m.receiveShadow = true; });
  return g;
}
function tongue(mat) {
  const N = 130, W = 44, geo = new THREE.BoxGeometry(1, 1, 1, N, 4, W), src = geo.attributes.position.array.slice(), T = .4, wide = 1.4;
  const m = new THREE.Mesh(geo, mat); m.castShadow = m.receiveShadow = true;
  const flat = 2.62, bend = .34, arc = bend * Math.PI / 2, step = (a, b, x) => { x = Math.min(1, Math.max(0, (x - a) / (b - a))); return x * x * (3 - 2 * x); };
  m.reach = len => {
    const p = geo.attributes.position.array;
    for (let i = 0; i < p.length; i += 3) {
      const s = (src[i] + .5) * len, fromTip = len - s; let y = src[i + 1] * T, z = src[i + 2] * wide;
      const tip = Math.sqrt(Math.max(0, 1 - Math.max(0, 1 - fromTip / .45) ** 2)); z *= .55 + .45 * tip;
      const edge = Math.max(Math.abs(src[i + 2]) * 2, 1 - fromTip / .5); y *= 1 - .45 * Math.max(0, edge) ** 10;
      if (src[i + 1] > .49) { const c = .4, u = Math.abs(((fromTip - .2) / c % 1 + 1) % 1 - .5) * 2, v = Math.abs(((src[i + 2] * wide) / c + 100.5) % 1 - .5) * 2; if (Math.abs(src[i + 2] * wide) < .6 && fromTip > .2) y -= .17 * (1 - step(.45, .72, u)) * (1 - step(.45, .72, v)); }
      let x, Y; const lift = .27;
      if (s < flat) { x = -.85 + s; Y = lift + y; }
      else { const a = Math.min(Math.PI / 2, (s - flat) / bend), rest = Math.max(0, s - flat - arc); x = -.85 + flat + (bend + y) * Math.sin(a); Y = lift - bend + (bend + y) * Math.cos(a) - rest; }
      p[i] = x; p[i + 1] = Y; p[i + 2] = z;
    }
    geo.attributes.position.needsUpdate = true; geo.computeVertexNormals();
  };
  return m;
}
export function mountIron(el, { dark, still }) {
  const r = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  r.setPixelRatio(Math.min(devicePixelRatio, 2)); r.toneMapping = THREE.NeutralToneMapping; r.shadowMap.enabled = true; r.shadowMap.type = THREE.PCFSoftShadowMap;
  el.append(r.domElement);
  const scene = new THREE.Scene(), cam = new THREE.PerspectiveCamera(26, 1, .1, 60), pm = new THREE.PMREMGenerator(r);
  scene.environment = pm.fromScene(studio(dark), .02).texture; scene.environmentIntensity = dark ? .85 : .6;
  const key = new THREE.DirectionalLight("#fff6e8", dark ? 2.5 : 2.5); key.position.set(-3, 7, 5); key.castShadow = true; key.shadow.mapSize.set(2048, 2048); key.shadow.radius = 9; key.shadow.blurSamples = 20; key.shadow.normalBias = .03;
  Object.assign(key.shadow.camera, { left: -5, right: 5, top: 5, bottom: -5 }); scene.add(key);
  const enamel = new THREE.MeshPhysicalMaterial({ color: "#0d5fe0", roughness: .45, clearcoat: 1, clearcoatRoughness: .06 }), steel = new THREE.MeshStandardMaterial({ color: "#174fae", roughness: .42, metalness: .15 });
  const bake = new THREE.MeshPhysicalMaterial({ color: "#ffb52e", roughness: .58, sheen: .5, sheenColor: "#ffe2a0" });
  const toy = new THREE.Group(), lid = new THREE.Group(), top = shell(enamel, steel, true), low = shell(enamel, steel), lick = tongue(bake);
  top.scale.y = -1; top.position.x = R; lid.position.set(-R, .06, 0); lid.add(top); toy.add(low, lid, lick);
  const pin = new THREE.Mesh(new THREE.CapsuleGeometry(.2, .9, 12, 32), enamel); pin.rotation.x = Math.PI / 2; pin.position.set(-R - .02, .02, 0); pin.castShadow = true; toy.add(pin);
  for (const [x, z] of [[-.7, .7], [.7, .7], [-.7, -.7], [.7, -.7]]) { const f = new THREE.Mesh(new THREE.CapsuleGeometry(.14, .16, 8, 24), steel); f.position.set(x, -1.08, z); f.castShadow = true; toy.add(f); }
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(40, 40), new THREE.ShadowMaterial({ opacity: dark ? .5 : .2 })); floor.rotation.x = -Math.PI / 2; floor.position.y = -1.3; floor.receiveShadow = true;
  scene.add(toy, floor);
  let want = .06, open = .06, v = 0, yaw = -.42, goal = -.42, raf, last = performance.now(), chat = 0, drag = null, shown = -1;
  const size = () => { const { width: w, height: h } = el.getBoundingClientRect(); if (!w || !h) return; r.setSize(w, h); cam.aspect = w / h; const far = 12.5 * Math.max(1, 1.12 / cam.aspect); cam.position.set(0, far * .27, far); cam.lookAt(.12, .42, 0); cam.updateProjectionMatrix(); draw(); };
  const draw = () => { lid.rotation.z = open * .92; toy.rotation.y = yaw; if (Math.abs(open - shown) > .002) { lick.reach(1.7 + Math.max(0, open) * 2.45); shown = open; } r.render(scene, cam); };
  const tick = now => {
    const dt = Math.min(.033, (now - last) / 1000); last = now;
    let aim = want; if (chat > 0) { chat -= dt; aim = want * (.72 + .28 * Math.sin(now / 62) * Math.sin(now / 171)); }
    if (still) { open = aim; yaw = goal; } else { v += ((aim - open) * 190 - v * 17) * dt; open += v * dt; yaw += (goal - yaw) * Math.min(1, dt * 7); }
    draw(); raf = requestAnimationFrame(tick);
  };
  const c = r.domElement; c.style.touchAction = "none"; c.style.cursor = "grab";
  c.onpointerdown = e => { drag = { y: e.clientY, x: e.clientX, open: want, moved: false }; c.setPointerCapture(e.pointerId); c.style.cursor = "grabbing"; };
  c.onpointermove = e => { const b = c.getBoundingClientRect(); if (drag) { if (Math.abs(e.clientY - drag.y) > 4) drag.moved = true; want = Math.min(1.08, Math.max(.06, drag.open + (drag.y - e.clientY) / 260)); } else goal = -.42 + ((e.clientX - b.left) / b.width - .5) * .5; };
  c.onpointerup = () => { if (drag && !drag.moved) chat = 1.4; drag = null; c.style.cursor = "grab"; };
  const ro = new ResizeObserver(size); ro.observe(el); size(); raf = requestAnimationFrame(tick);
  return { open: x => { want = x; }, talk: () => { chat = 1.4; }, get at() { return open; }, stop() { cancelAnimationFrame(raf); ro.disconnect(); r.dispose(); pm.dispose(); c.remove(); } };
}
