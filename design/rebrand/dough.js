// A sheet of bubble-waffle batter, lit per pixel: every bubble is { x, y, r, press } in CSS px, and r springs to its goal.
const MAX = 150;
const VERT = "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}";
const FRAG = `precision highp float;uniform vec2 res;uniform float px;uniform int n;uniform vec4 b[${MAX}];uniform vec3 base,dome,glow;
float H(vec2 p){float h=0.;for(int i=0;i<${MAX};i++){if(i>=n)break;vec4 c=b[i];float d=length(p-c.xy)/c.z;if(d>1.22)continue;float k=d<1.?sqrt(1.-d*d*.94):.245*pow(max(0.,1.-(d-1.)/.22),2.5);h=max(h,k*c.z*.72*(1.-c.w*1.25));if(c.w>.5&&d<1.)h=min(h,k*c.z*.72*(1.-c.w*1.25));}return h;}
void main(){vec2 p=vec2(gl_FragCoord.x,res.y-gl_FragCoord.y)/px;float e=1.2;float h=H(p),hx=H(p+vec2(e,0.))-H(p-vec2(e,0.)),hy=H(p+vec2(0.,e))-H(p-vec2(0.,e));
vec3 N=normalize(vec3(-hx,-hy,2.*e));vec3 L=normalize(vec3(-.5,-.75,.75));float df=dot(N,L)*.5+.5;
float up=smoothstep(1.,7.,h);vec3 lit=mix(base,dome,up);vec3 deep=lit*lit*vec3(.98,.62,.78);vec3 col=mix(deep,lit*1.05,smoothstep(.12,.82,df));
vec3 V=vec3(0.,0.,1.),Rf=reflect(-V,N);vec2 q=vec2(Rf.x+.5,Rf.y+.58);q=mat2(.76,-.65,.65,.76)*q;vec2 bx=abs(q)-vec2(.045,.2);float s1=smoothstep(.13,.02,length(max(bx,0.)))*step(.05,N.z);float bounce=pow(max(0.,dot(N,normalize(vec3(.6,.7,.35)))),3.);
col+=glow*bounce*.22*up;col=mix(col,vec3(1.),s1*.8*up);float fres=pow(1.-max(0.,N.z),3.);col+=glow*fres*.1*up;gl_FragColor=vec4(col,1.);}`;
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255);
export function mountDough(el, { base, dome, glow, layout, frame, still, press }) {
  const c = document.createElement("canvas"); c.className = "dough"; el.prepend(c);
  const gl = c.getContext("webgl", { antialias: false }), sh = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(o)); return o; };
  const pr = gl.createProgram(); gl.attachShader(pr, sh(gl.VERTEX_SHADER, VERT)); gl.attachShader(pr, sh(gl.FRAGMENT_SHADER, FRAG)); gl.linkProgram(pr); gl.useProgram(pr);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.bindAttribLocation(pr, 0, "p"); gl.vertexAttribPointer(gl.getAttribLocation(pr, "p"), 2, gl.FLOAT, false, 0, 0);
  const U = k => gl.getUniformLocation(pr, k), px = Math.min(devicePixelRatio, 1.5); gl.uniform3fv(U("base"), rgb(base)); gl.uniform3fv(U("dome"), rgb(dome)); gl.uniform3fv(U("glow"), rgb(glow)); gl.uniform1f(U("px"), px);
  const uB = U("b"), uN = U("n"), uR = U("res"), buf = new Float32Array(MAX * 4); let dots = [], raf, last = performance.now(), dirty = true;
  const size = () => { const w = el.clientWidth, h = el.clientHeight; if (!w || !h) return; c.width = w * px; c.height = h * px; gl.viewport(0, 0, c.width, c.height); gl.uniform2f(uR, c.width, c.height); const old = new Map(dots.map(d => [d.key, d])); dots = layout(w, h).slice(0, MAX).map(d => ({ v: 0, press: 0, pv: 0, down: 0, ...d, r: old.get(d.key)?.r ?? d.r, goal: d.r })); dirty = true; };
  const tick = now => { const dt = Math.min(.033, (now - last) / 1000); last = now; frame?.(dots, now); let moving = dirty;
    for (const d of dots) { const to = d.down > now || d.held ? 1 : 0; if (still) { d.r = d.goal; d.press = to; } else { d.v += ((d.goal - d.r) * 210 - d.v * 16) * dt; d.r += d.v * dt; d.pv += ((to - d.press) * 420 - d.pv * 22) * dt; d.press += d.pv * dt; } if (Math.abs(d.v) + Math.abs(d.pv) > .02 || Math.abs(d.goal - d.r) > .05 || Math.abs(to - d.press) > .01) moving = true; }
    if (moving) { dots.forEach((d, i) => buf.set([d.x, d.y, d.r, d.press], i * 4)); gl.uniform4fv(uB, buf); gl.uniform1i(uN, dots.length); gl.drawArrays(gl.TRIANGLES, 0, 3); dirty = false; }
    raf = requestAnimationFrame(tick); };
  if (press) { const hit = e => { const o = c.getBoundingClientRect(), x = e.clientX - o.left, y = e.clientY - o.top; return dots.find(d => !d.fixed && Math.hypot(d.x - x, d.y - y) < d.r); }; let on = null; c.style.touchAction = "none"; c.style.cursor = "pointer"; c.onpointerdown = e => { on = hit(e); if (on) on.held = true; }; c.onpointermove = e => { if (!e.buttons) return; const d = hit(e); if (d && d !== on) { if (on) { on.held = false; on.down = performance.now() + 900; } on = d; d.held = true; } }; c.onpointerup = c.onpointercancel = () => { if (on) { on.held = false; on.down = performance.now() + 900; on = null; } }; }
  const ro = new ResizeObserver(size); ro.observe(el); size(); raf = requestAnimationFrame(tick);
  return { get dots() { return dots; }, relayout: size, stop() { cancelAnimationFrame(raf); ro.disconnect(); gl.getExtension("WEBGL_lose_context")?.loseContext(); c.remove(); } };
}
