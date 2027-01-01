/** Desktop experiment. No context, worker, animation loop or shader is
 * created until explicitly opened. Use a separate canvas from the 2D views. */
import type { VisualizerFrame } from "./types";
const VERTEX = `#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  uv = p;
  gl_Position = vec4(p*2.-1.,0.,1.);
}`;
const FRAGMENT = `#version 300 es
precision highp float;
in vec2 uv;
out vec4 color;
uniform vec3 tint;
uniform vec3 base;
uniform vec4 sound;
void main() {
  float t = sound.x;
  vec2 p = uv - .5;
  float x = 4.*p.x;
  vec3 light = vec3(0.);
  for (int i = 0; i < 3; i++) {
    float z = float(i);
    float phase = t*(.45+.13*z)+z*1.95;
    float wave = .115*sin(x+phase)+.065*cos(1.7*x-.8*phase)+.16*sound.y*sin(x-.5*t);
    float d = p.y-wave+(z-1.)*.095;
    float edge = exp(-abs(d)*63.);
    float mist = exp(-abs(d)*mix(5.,33.,1.-smoothstep(-.05,.08,d)));
    float grain = .8+.2*sin(92.*x+7.*sin(x+phase)+phase);
    vec3 hue = mix(tint,tint.zxy,.32*z);
    light += hue*(mist*(.15+.34*sound.z)+edge*(.22+.6*sound.w))*mix(1.,grain,sound.w);
  }
  color=vec4(base+light*(1.-smoothstep(.24,.62,distance(uv,vec2(.5)))),1.);
}`;

export interface AuroraOptions {
  /** Linear input ranges of 0–1 for the background and artwork RGB triples. */
  base: [number, number, number];
  tint: [number, number, number];
  reducedMotion?: boolean;
  speed?: number;
  intensity?: number;
}
const unit = (v: number) => (Number.isFinite(v) ? Math.max(0, Math.min(1, v)) : 0);

export function createAurora(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext("webgl2", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
  });
  if (!gl) return null;
  const program = gl.createProgram();
  if (!program) return null;
  for (const [type, src] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) {
      gl.deleteProgram(program);
      return null;
    }
    gl.shaderSource(shader, src);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    return null;
  }
  const tint = gl.getUniformLocation(program, "tint");
  const base = gl.getUniformLocation(program, "base");
  const sound = gl.getUniformLocation(program, "sound");
  let closed = false;
  return {
    /** Supply media time in seconds and frames from ["glow", "spectrogram"].
     * With reduced motion draw a single still without an audio subscription. */
    draw(seconds: number, frame: VisualizerFrame | undefined, o: AuroraOptions) {
      if (closed || gl.isContextLost()) return false;
      if (document.hidden || !canvas.width || !canvas.height) return true;
      gl.viewport(0, 0, canvas.width, canvas.height);
      gl.useProgram(program);
      gl.uniform3fv(tint, o.tint);
      gl.uniform3fv(base, o.base);
      const level = o.reducedMotion ? 0 : unit(o.intensity ?? 1);
      const bands = frame?.spectrogram;
      let top = -90;
      if (bands) for (let i = 40; i < bands.length; i++) top = Math.max(top, bands[i] ?? -90);
      gl.uniform4f(
        sound,
        o.reducedMotion ? 0 : seconds * Math.max(0, Math.min(2, o.speed ?? 1)),
        level * unit(frame?.glow?.bass ?? 0),
        level * unit(frame?.glow?.loudness ?? 0),
        level * unit((top + 80) / 65),
      );
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      return true;
    },
    dispose() {
      if (!closed) {
        gl.useProgram(null);
        gl.deleteProgram(program);
        closed = true;
      }
    },
  };
}
