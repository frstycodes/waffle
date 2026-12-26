// The inside of a waffle iron: studs on a plate, and heat that spreads through the gaps between them.
import { screen } from "./gl.js";
const GX = 56, GY = 36;
const FRAG = `uniform vec2 res,cell,off;uniform float px,skew,gap,rad,light,big;uniform sampler2D t;
float h2(vec2 p){return fract(sin(dot(p,vec2(41.3,289.1)))*43758.5453);}float gr(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(h2(i),h2(i+vec2(1.,0.)),f.x),mix(h2(i+vec2(0.,1.)),h2(i+1.),f.x),f.y);}
float box(vec2 p,vec2 b,float r){vec2 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
vec3 hot(float T){vec3 c=mix(vec3(.040,.036,.036),vec3(.30,.035,.012),smoothstep(0.,.26,T));c=mix(c,vec3(.93,.20,.035),smoothstep(.2,.5,T));c=mix(c,vec3(1.,.47,.13),smoothstep(.45,.74,T));return mix(c,vec3(1.,.86,.62),smoothstep(.72,1.,T));}
vec3 hotL(float T){vec3 c=mix(vec3(.835,.822,.812),vec3(1.,.60,.38),smoothstep(.04,.3,T));c=mix(c,vec3(1.,.38,.12),smoothstep(.25,.62,T));return mix(c,vec3(1.,.62,.40),smoothstep(.7,1.,T));}
float D(vec2 p){vec2 q=p-off;q.x+=q.y*skew;vec2 f=q-(floor(q/cell)+.5)*cell;return box(f,(cell-gap)*.5,rad);}
void main(){vec2 p=vec2(gl_FragCoord.x,res.y-gl_FragCoord.y)/px;vec2 uv=p*px/res;float T=texture2D(t,uv).r;float d=D(p);
vec2 g=vec2(D(p+vec2(.7,0.))-D(p-vec2(.7,0.)),D(p+vec2(0.,.7))-D(p-vec2(0.,.7)));float bw=big>.5?cell.x*.17:clamp(gap*.55,3.,12.);float m=big>.5?smoothstep(-bw*.93,-bw*1.07,d):smoothstep(0.,-bw,d);vec3 N=normalize(vec3(g*.7*(1.-m)*(big>.5?1.05:1.),.55+m*.6));if(big>.5)N=normalize(N+vec3(gr(p*1.1)-.5,gr(p*1.1+37.)-.5,0.)*.13);vec3 L=normalize(vec3(-.45,-.8,.65));float df=max(0.,dot(N,L));if(big>.5){float side=1.-m;df=mix(df,df*1.25+.06,side);}float sp=pow(max(0.,dot(reflect(-L,N),vec3(0.,0.,1.))),18.);
vec3 e=light>.5?hotL(T):hot(T);vec3 g0=e*mix(.62,1.,smoothstep(0.,gap*.42,d));if(light>.5)g0=mix(e*.93,e,smoothstep(0.,gap*.42,d));
vec3 s;if(light>.5){s=vec3(.965,.957,.95)*mix(.86,1.05,df);s=mix(s,vec3(1.,.66,.45),exp(d/(gap*.8))*smoothstep(.1,.8,T)*.75);}
else{s=vec3(.098,.093,.093)*(.55+df*1.05)+vec3(.05,.045,.045)*(1.-uv.y)*m+sp*.10;s+=hot(T)*exp(d/(gap*.7))*(big>.5?.95:.62)*T+hot(T*.66)*T*T*(big>.5?.16:.5);}
float aa=.75/px;vec3 col=mix(g0,s,smoothstep(aa,-aa,d));if(light<.5)col+=vec3(1.,.30,.06)*T*T*.09;
col+=(fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453)-.5)/255.*1.5;gl_FragColor=vec4(col,1.);}`;
export function mountPlate(el, { light, layout, warmth, sources, still, press }) {
  const s = screen(el, FRAG), { gl, u } = s, T = new Float32Array(GX * GY), U = new Float32Array(GX * GY), out = new Uint8Array(GX * GY); let W = 1, H = 1, raf, last = performance.now(), ptr = null, first = true;
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE); for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR); gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  gl.uniform1f(u("light"), light ? 1 : 0);
  let dirty = true;
  const size = () => { const f = s.fit(); if (!f) return; [W, H] = f; const l = layout(W, H); gl.uniform2f(u("cell"), ...l.cell); gl.uniform2f(u("off"), ...(l.off || [0, 0])); gl.uniform1f(u("skew"), l.skew || 0); gl.uniform1f(u("gap"), l.gap); gl.uniform1f(u("rad"), l.rad); gl.uniform1f(u("big"), l.big ? 1 : 0); dirty = true; };
  const tick = now => {
    const dt = Math.min(.033, (now - last) / 1000), hots = [...(sources?.(W, H) || [])]; last = now; if (ptr) hots.push([ptr.x, ptr.y, .95, 95]);
    let moved = 0; const k = still || first ? 1 : 1 - Math.exp(-dt * 1.5), up = still || first ? 1 : 1 - Math.exp(-dt * 7);
    for (let j = 0; j < GY; j++) for (let i = 0; i < GX; i++) {
      const n = j * GX + i, x = (i + .5) / GX * W, y = (j + .5) / GY * H, l = T[i ? n - 1 : n], r = T[i < GX - 1 ? n + 1 : n], a = T[j ? n - GX : n], b = T[j < GY - 1 ? n + GX : n];
      let aim = warmth ? warmth(x / W, y / H, W, H) : 0; for (const [hx, hy, amt, rad] of hots) aim = Math.max(aim, amt * Math.exp(-(((x - hx) ** 2 + (y - hy) ** 2) / (rad * rad))));
      const t = T[n] + ((l + r + a + b) / 4 - T[n]) * (first ? 0 : Math.min(.24, dt * 9)), v = t + (aim - t) * (aim > t ? up : k); U[n] = v; moved = Math.max(moved, Math.abs(v - T[n]));
    }
    T.set(U); first = false;
    if (moved > .0008 || dirty) { for (let n = 0; n < T.length; n++) out[n] = Math.min(255, Math.max(0, T[n] * 255)); gl.texImage2D(gl.TEXTURE_2D, 0, gl.LUMINANCE, GX, GY, 0, gl.LUMINANCE, gl.UNSIGNED_BYTE, out); s.draw(); dirty = false; }
    raf = requestAnimationFrame(tick);
  };
  if (press) { el.addEventListener("pointermove", e => { const b = s.c.getBoundingClientRect(); ptr = { x: e.clientX - b.left, y: e.clientY - b.top }; }); el.addEventListener("pointerleave", () => ptr = null); }
  const ro = new ResizeObserver(size); ro.observe(el); size(); raf = requestAnimationFrame(tick);
  return { set warmth(f) { warmth = f; }, stop() { cancelAnimationFrame(raf); ro.disconnect(); s.stop(); } };
}
