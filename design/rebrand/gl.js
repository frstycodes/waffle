// One triangle over the whole element and a fragment shader: the frame every shader scene here shares.
export function screen(el, frag, maxPx = 2) {
  const c = document.createElement("canvas"); c.className = "dough"; el.prepend(c);
  const gl = c.getContext("webgl", { antialias: false }), sh = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(o)); return o; };
  const p = gl.createProgram(); gl.attachShader(p, sh(gl.VERTEX_SHADER, "attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}")); gl.attachShader(p, sh(gl.FRAGMENT_SHADER, "precision highp float;" + frag)); gl.linkProgram(p); gl.useProgram(p);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW); const a = gl.getAttribLocation(p, "p"); gl.enableVertexAttribArray(a); gl.vertexAttribPointer(a, 2, gl.FLOAT, false, 0, 0);
  const at = {}, u = k => at[k] ??= gl.getUniformLocation(p, k), px = Math.min(devicePixelRatio, maxPx);
  return { c, gl, u, px, fit() { const w = el.clientWidth, h = el.clientHeight; if (!w || !h) return null; c.width = w * px; c.height = h * px; gl.viewport(0, 0, c.width, c.height); gl.uniform2f(u("res"), c.width, c.height); gl.uniform1f(u("px"), px); return [w, h]; }, draw() { gl.drawArrays(gl.TRIANGLES, 0, 3); }, stop() { gl.getExtension("WEBGL_lose_context")?.loseContext(); c.remove(); } };
}
