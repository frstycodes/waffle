// The window rippling where the ball lands, over a picture of it: the wave src/settings/first_run/opening.rs asks for.
const VERT = "attribute vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }";
const FRAG = `precision highp float; uniform sampler2D view; uniform vec2 size, at; uniform float t, k;
void main() { vec2 p = vec2(gl_FragCoord.x / k, size.y - gl_FragCoord.y / k), d = p - at; float far = length(d), s = max(0., t - far / 1700.), a = sin(15. * s) * exp(-4.2 * s) * smoothstep(1.5, 1., t);
  gl_FragColor = vec4(texture2D(view, (p + 13. * a * d / max(far, 1.)) / size).rgb + .07 * a + (fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5) / 128., 1.); }`;
export function ripple(to, view) {
  to.width = view.width; to.height = view.height;
  const gl = to.getContext("webgl", { alpha: false, antialias: false, depth: false }); if (!gl) return () => false;
  const prog = gl.createProgram(); for (const [type, src] of [[gl.VERTEX_SHADER, VERT], [gl.FRAGMENT_SHADER, FRAG]]) { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); gl.attachShader(prog, s); }
  gl.linkProgram(prog); if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return () => false; gl.useProgram(prog);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.bindAttribLocation(prog, 0, "p"); gl.vertexAttribPointer(gl.getAttribLocation(prog, "p"), 2, gl.FLOAT, false, 0, 0);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); for (const [k, v] of [[gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE], [gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  const u = n => gl.getUniformLocation(prog, n), scale = view.width / 1200, at = { size: u("size"), at: u("at"), t: u("t"), k: u("k") };
  const paint = (t, [x, y]) => { gl.viewport(0, 0, to.width, to.height); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, view); gl.uniform2f(at.size, to.width / scale, to.height / scale); gl.uniform2f(at.at, x, y); gl.uniform1f(at.t, t); gl.uniform1f(at.k, scale); gl.drawArrays(gl.TRIANGLES, 0, 3); return true; };
  // Once now, so the first real one doesn't wait for the shader.
  paint(0, [0, 0]); return paint;
}
