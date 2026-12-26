// A steel fork, traced per pixel. Its tines are a level meter, and they ring when something crosses them.
import { screen } from "./gl.js";
const FRAG = `uniform vec2 res;uniform float px,ang,zoom;uniform vec2 mid,tilt;uniform vec4 len,bend;uniform vec3 bg;
float smin(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
float rb(vec2 p,vec2 b,float r){vec2 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,q.y),0.)-r;}
float tine(vec2 p,float x,float l){float top=.95+l*2.35;float c=(top+.1)*.5;float w=mix(.146,.094,clamp((p.y-.5)/2.6,0.,1.));return rb(p-vec2(x,c),vec2(w,(top-.1)*.5),w*.98);}
float flex(float v,float y){float k=clamp((y-.45)/2.3,0.,1.);return v*k*k;}
float solid(vec2 p,float z,float d2,float th){vec2 w=vec2(d2+.055,abs(z)-th+.055);return min(max(w.x,w.y),0.)+length(max(w,0.))-.055;}
float curve(float y){return .30*sin(clamp((y+.35)*.95,-1.5,2.2))*smoothstep(-2.6,.3,y);}
float crown(float x,float y){return min(1.7*x*x,.05)*smoothstep(.5,1.1,y);}
float map(vec3 p){float z0=curve(p.y)+.10*p.x*p.x*smoothstep(-.6,.4,p.y);z0-=.62*p.x*p.x*smoothstep(-.7,-1.7,p.y);float z=p.z-z0;float tt=mix(.02,.078,smoothstep(.12,.95,p.y));
float bowl=rb(p.xy-vec2(0.,.12),vec2(.80,.52),.46);float neck=rb(p.xy-vec2(0.,-3.1),vec2(mix(.115,.235,smoothstep(-.6,-3.6,p.y)),2.9),.11);float body=solid(p.xy,z,smin(bowl,neck,.95),mix(.085,.115,smoothstep(-.4,-1.4,p.y)));
float a=solid(p.xy,z-flex(bend.x,p.y)+crown(p.x+.645,p.y),tine(p.xy,-.645,len.x),tt);a=min(a,solid(p.xy,z-flex(bend.y,p.y)+crown(p.x+.215,p.y),tine(p.xy,-.215,len.y),tt));a=min(a,solid(p.xy,z-flex(bend.z,p.y)+crown(p.x-.215,p.y),tine(p.xy,.215,len.z),tt));a=min(a,solid(p.xy,z-flex(bend.w,p.y)+crown(p.x-.645,p.y),tine(p.xy,.645,len.w),tt));
return smin(body,a,.07);}
mat2 R(float a){float c=cos(a),s=sin(a);return mat2(c,-s,s,c);}
vec3 loc(vec3 p){p.yz=R(tilt.y)*p.yz;p.xz=R(tilt.x)*p.xz;return p;}
float scene(vec3 p){p.xy=R(ang)*(p.xy-mid);return map(loc(p));}
vec3 env(vec3 r){float y=r.y+r.x*.22;vec3 st=mix(vec3(.17,.18,.185),vec3(.66,.685,.70),smoothstep(-.42,.10,y));st=mix(st,vec3(1.02),smoothstep(.10,.24,y)*smoothstep(.78,.56,y));st=mix(st,vec3(.34,.36,.37),smoothstep(.62,.95,y));st=mix(st,vec3(.92),smoothstep(-.52,-.62,y)*smoothstep(-.86,-.74,y)*.8);vec3 table=bg*mix(.45,1.25,smoothstep(-.4,.8,r.y));return mix(table,st,smoothstep(-.35,.30,r.z));}
void main(){vec2 uv=(gl_FragCoord.xy-res*.5)/res.y*zoom;vec3 ro=vec3(0.,0.,14.),rd=normalize(vec3(uv,0.)-ro);float t=12.2,d=0.,near=1e3,tn=t;float pix=zoom/res.y;bool hit=false;
for(int i=0;i<72;i++){d=scene(ro+rd*t);if(d<near){near=d;tn=t;}if(d<.0012){hit=true;break;}t+=d*.62;if(t>16.5)break;}
vec3 fl=ro+rd*((-1.05-ro.z)/rd.z);vec3 Ls=normalize(vec3(-.42,.62,1.));float sh=1.;float s=.12;for(int i=0;i<22;i++){float h=scene(fl+Ls*s);sh=min(sh,.5+.5*h/(.17*s));if(sh<0.)break;s+=clamp(h*.7,.05,.3);if(s>3.6)break;}sh=max(sh,0.);sh=sh*sh*(3.-2.*sh);
vec3 col=bg*(1.04-.10*length(uv/zoom))*mix(.50,1.,sh);
float cov=hit?1.:clamp(1.-near/(pix*1.1),0.,1.);
if(cov>0.){vec3 p=ro+rd*(hit?t:tn);vec2 e=vec2(.0022,0.);vec3 N=normalize(vec3(scene(p+e.xyy)-scene(p-e.xyy),scene(p+e.yxy)-scene(p-e.yxy),scene(p+e.yyx)-scene(p-e.yyx)));vec3 r=reflect(rd,N);vec3 m=env(r)*vec3(.93,.95,.965);m+=pow(1.-max(0.,dot(N,-rd)),4.)*.25;float ao=clamp(scene(p+N*.22)/.22,0.,1.);m*=mix(.55,1.,ao);col=mix(col,m,cov);}
col+=(fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453)-.5)/255.;gl_FragColor=vec4(col,1.);}`;
const rgb = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16) / 255);
export function mountFork(el, { bg, still, pose }) {
  const s = screen(el, FRAG, 1.5), { gl, u } = s; gl.uniform3fv(u("bg"), rgb(bg));
  const len = [.2, .2, .2, .2], goal = [.8, 1, .62, .9], lv = [0, 0, 0, 0], amp = [0, 0, 0, 0], since = [0, 0, 0, 0], tilt = [0, 0], want = [0, 0]; let P = { ang: 0, zoom: 7, mid: [0, 0] }, raf, last = performance.now(), W = 1, H = 1, dirty = true, was = null;
  const size = () => { const f = s.fit(); if (!f) return; [W, H] = f; P = pose(W, H); gl.uniform1f(u("ang"), P.ang); gl.uniform1f(u("zoom"), P.zoom); gl.uniform2f(u("mid"), ...P.mid); dirty = true; };
  const pluck = (i, k = 1) => { amp[i] = .34 * k; since[i] = 0; };
  s.c.style.touchAction = "none";
  s.c.onpointermove = e => { const b = s.c.getBoundingClientRect(), x = ((e.clientX - b.left) - b.width / 2) / b.height * P.zoom - P.mid[0], y = (b.height / 2 - (e.clientY - b.top)) / b.height * P.zoom - P.mid[1], c = Math.cos(P.ang), n = Math.sin(P.ang), lx = c * x + n * y, ly = -n * x + c * y; want[0] = ((e.clientX - b.left) / b.width - .5) * .35; want[1] = ((e.clientY - b.top) / b.height - .5) * .25;
    if (was && ly > .3 && ly < 3.2) [-.645, -.215, .215, .645].forEach((q, i) => { if ((was[0] - q) * (lx - q) < 0) pluck(i, Math.sign(lx - was[0]) || 1); }); was = [lx, ly]; };
  s.c.onpointerleave = () => { was = null; want[0] = want[1] = 0; };
  s.c.onclick = () => [0, 1, 2, 3].forEach(i => setTimeout(() => pluck(i), i * 70));
  const tick = now => { const dt = Math.min(.033, (now - last) / 1000); last = now; let go = dirty; const b = [0, 0, 0, 0];
    for (let i = 0; i < 4; i++) { if (still) { if (len[i] !== goal[i]) go = true; len[i] = goal[i]; continue; } lv[i] += ((goal[i] - len[i]) * 130 - lv[i] * 13) * dt; len[i] += lv[i] * dt; since[i] += dt; const a = amp[i] * Math.exp(-since[i] * 2.6); b[i] = a * Math.sin(since[i] * (46 + i * 5)); if (Math.abs(a) > .002 || Math.abs(lv[i]) > .003 || Math.abs(goal[i] - len[i]) > .003) go = true; }
    for (let i = 0; i < 2; i++) { const d = want[i] - tilt[i]; if (Math.abs(d) > .001) go = true; tilt[i] += still ? 0 : d * Math.min(1, dt * 6); }
    if (go) { gl.uniform4f(u("len"), ...len); gl.uniform4f(u("bend"), ...b); gl.uniform2f(u("tilt"), ...tilt); s.draw(); dirty = false; } raf = requestAnimationFrame(tick); };
  const ro = new ResizeObserver(size); ro.observe(el); size(); raf = requestAnimationFrame(tick);
  return { tines(a) { a.forEach((v, i) => goal[i] = v); }, strum() { if (!still) s.c.onclick(); }, stop() { cancelAnimationFrame(raf); ro.disconnect(); s.stop(); } };
}
