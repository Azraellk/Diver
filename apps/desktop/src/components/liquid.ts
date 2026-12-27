// The moving background and the liquid glass, drawn on the GPU.
//
// First a flowing, silk-like field of colour is drawn to a small texture. Then
// each glass panel samples it through a curved rim: light bends most at the
// edge, and red, green and blue bend by different amounts, as in real glass.
import { useSyncExternalStore } from "react";

type Colour = [number, number, number];
export type Palette = [Colour, Colour, Colour];

/** Accent crimson, violet and a pale pink light. */
export const ACCENT_PALETTE: Palette = [
  [0.86, 0.0, 0.29],
  [0.3, 0.05, 0.46],
  [1.0, 0.56, 0.66],
];

export interface Look {
  background: "Glow" | "Dots" | "Off";
  /** False keeps the picture still. */
  moving: boolean;
  bass: number;
  palette: Palette;
}

const MOST = 6;
/** Panels to draw as glass, and how much colour each lets through. */
const panels = new Map<HTMLElement, number>();
let ready = false;
const watchers = new Set<() => void>();

function setReady(on: boolean) {
  ready = on;
  watchers.forEach((w) => w());
}

/** Whether the GPU is drawing the glass. If not, CSS does. */
export const useLiquidReady = () =>
  useSyncExternalStore(
    (w) => {
      watchers.add(w);
      return () => watchers.delete(w);
    },
    () => ready,
  );

export function addPanel(element: HTMLElement, vivid: number): () => void {
  panels.set(element, vivid);
  return () => panels.delete(element);
}

const VERTEX = `#version 300 es
in vec2 at;
void main() { gl_Position = vec4(at, 0.0, 1.0); }`;

const FIELD = `#version 300 es
precision highp float;
uniform vec2 uSize;
uniform float uTime;
uniform vec3 uA, uB, uC;
out vec4 result;
void main() {
  vec2 p = (gl_FragCoord.xy / uSize - 0.5) * vec2(uSize.x / uSize.y, 1.0) * 1.7;
  for (int i = 1; i < 5; i++) {
    float n = float(i);
    p += 0.5 / n * sin(p.yx * n * 1.3 + vec2(uTime * 0.23, uTime * 0.19) + n * 1.7);
  }
  float a = 0.5 + 0.5 * sin(p.x * 1.3 + p.y * 1.9);
  float b = 0.5 + 0.5 * sin(p.x * 2.4 - p.y * 1.1 + a * 2.0);
  vec3 c = mix(vec3(0.05, 0.02, 0.05), uA, smoothstep(0.2, 0.95, a) * 0.9);
  c = mix(c, uB, smoothstep(0.5, 1.0, b) * 0.7);
  c = mix(c, uC, smoothstep(0.6, 1.0, a * b) * 0.6);
  float fold = abs(fract(p.x * 0.5 + p.y * 0.33) - 0.5);
  c += uC * smoothstep(0.02, 0.0, fold) * 0.3;
  result = vec4(c, 1.0);
}`;

const GLASS = `#version 300 es
precision highp float;
uniform sampler2D uField;
uniform vec2 uSize;     // In CSS pixels.
uniform float uScale;
uniform float uTime;
uniform float uOutside; // How much of the field shows between the panels.
uniform float uDots;
uniform float uBass;
uniform vec2 uPointer;
uniform int uCount;
uniform vec4 uBox[${MOST}];   // Left, top, width, height.
uniform float uVivid[${MOST}];
out vec4 result;

const vec3 INK = vec3(0.035, 0.035, 0.043);
const float RADIUS = 28.0;
const float BEVEL = 30.0;

vec3 field(vec2 p) {
  vec2 uv = p / uSize;
  return texture(uField, vec2(uv.x, 1.0 - uv.y)).rgb;
}

float dots(vec2 p) {
  if (uDots <= 0.0) return 0.0;
  float d = length(mod(p, 30.0) - 15.0);
  float away = smoothstep(0.25, 0.75, length(p / uSize - 0.5));
  return smoothstep(1.5, 0.6, d) * uDots * away;
}

void main() {
  vec2 p = vec2(gl_FragCoord.x / uScale, uSize.y - gl_FragCoord.y / uScale);
  vec3 colour = INK + field(p) * uOutside + dots(p);

  for (int i = 0; i < uCount; i++) {
    vec2 halfSize = uBox[i].zw * 0.5;
    vec2 q = p - uBox[i].xy - halfSize;
    vec2 side = vec2(q.x < 0.0 ? -1.0 : 1.0, q.y < 0.0 ? -1.0 : 1.0);
    float radius = min(RADIUS, min(halfSize.x, halfSize.y));
    vec2 w = abs(q) - halfSize + radius;
    float g = max(w.x, w.y);
    float dist = (g > 0.0 ? length(max(w, 0.0)) : g) - radius;
    if (dist > 30.0) continue;
    // A soft shadow under the glass.
    colour *= 1.0 - 0.4 * exp(-max(dist, 0.0) / 9.0);
    if (dist > 0.7) continue;

    vec2 normal = side * (g > 0.0 ? normalize(max(w, 0.0) + 1e-4) : (w.x > w.y ? vec2(1, 0) : vec2(0, 1)));
    float depth = max(-dist, 0.0);
    float t = 1.0 - min(depth / BEVEL, 1.0);
    float bend = 1.0 - sqrt(max(0.0, 1.0 - t * t));

    // The surface is never quite still.
    vec2 ripple = 7.0 * vec2(sin(q.y * 0.016 + uTime * 0.9), cos(q.x * 0.013 - uTime * 0.7));
    float swell = 1.0 + 0.25 * sin(uTime * 0.8 + (q.x + q.y) * 0.012);
    vec2 pull = -normal * bend * 130.0 * swell;
    vec2 base = p + ripple * (0.4 + t);
    vec3 light = vec3(
      field(base + pull * 0.72).r,
      field(base + pull).g,
      field(base + pull * 1.34).b);
    light += dots(base + pull);

    // Darker in the middle, so words stay easy to read; clear at the rim.
    float vivid = uVivid[i] * (1.0 + uBass * 0.18);
    float clear = mix(vivid, 1.0, bend * 0.8);
    light = mix(INK * 1.5, light * 0.95, clear * 0.8);
    light += 0.018;

    // Thin-film colours where the glass is steepest.
    float turn = dot(normal, vec2(0.8, -0.6)) * 2.6 + uTime * 0.35 + (q.x - q.y) * 0.006;
    vec3 film = mix(vec3(1.0, 0.05, 0.38), vec3(0.55, 0.25, 1.0), 0.5 + 0.5 * sin(turn));
    film = mix(film, vec3(1.0, 0.62, 0.45), smoothstep(0.5, 1.0, sin(turn * 1.3 + 2.0)));
    light += film * pow(t, 5.0) * 0.42 * (0.35 + 0.65 * abs(sin(turn * 0.5)));

    // The bright line around the edge. Its strongest points drift slowly, and
    // it lights up near the mouse.
    float along = uTime * 0.12 + 2.2;
    float facing = abs(dot(normal, vec2(cos(along), sin(along))));
    float near = exp(-length(p - uPointer) / 130.0);
    float line = smoothstep(1.5, 0.3, abs(dist + 0.9));
    light += line * (0.14 + 0.62 * pow(facing, 4.0) + near * 0.5);
    light += near * t * 0.09;
    // A second, softer reflection just inside.
    light += smoothstep(3.5, 0.0, abs(depth - 6.0)) * pow(facing, 6.0) * 0.1;

    colour = mix(colour, light, smoothstep(0.7, -0.5, dist));
  }
  // A little noise hides steps in dark gradients.
  float noise = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
  result = vec4(colour + (noise - 0.5) / 255.0, 1.0);
}`;

function program(gl: WebGL2RenderingContext, fragment: string): WebGLProgram | null {
  const made = gl.createProgram();
  for (const [type, text] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, fragment],
  ] as const) {
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    gl.attachShader(made, shader);
  }
  gl.bindAttribLocation(made, 0, "at");
  gl.linkProgram(made);
  if (gl.getProgramParameter(made, gl.LINK_STATUS)) return made;
  console.error("Liquid glass couldn't start:", gl.getProgramInfoLog(made));
  return null;
}

/** Draws until the returned function is called. Null if the GPU can't. */
export function startLiquid(canvas: HTMLCanvasElement, look: () => Look): (() => void) | null {
  const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, depth: false });
  if (!gl) return null;
  const fieldPass = program(gl, FIELD);
  const glassPass = program(gl, GLASS);
  if (!fieldPass || !glassPass) return null;

  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  for (const [name, value] of [
    [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
    [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
    [gl.TEXTURE_WRAP_S, gl.MIRRORED_REPEAT],
    [gl.TEXTURE_WRAP_T, gl.MIRRORED_REPEAT],
  ] as const) {
    gl.texParameteri(gl.TEXTURE_2D, name, value);
  }
  const frame = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);

  const places = new Map<string, WebGLUniformLocation | null>();
  const at = (p: WebGLProgram, name: string) => {
    const key = (p === fieldPass ? "f" : "g") + name;
    if (!places.has(key)) places.set(key, gl.getUniformLocation(p, name));
    return places.get(key) ?? null;
  };

  const pointer = { x: -999, y: -999 };
  const point = (e: PointerEvent) => {
    pointer.x = e.clientX;
    pointer.y = e.clientY;
  };
  window.addEventListener("pointermove", point, { passive: true });

  const now: Palette = [...look().palette];
  let time = 40;
  let last = 0;
  let drawn = "";
  let request = 0;
  let small = { w: 0, h: 0 };
  const boxes = new Float32Array(MOST * 4);
  const vivid = new Float32Array(MOST);

  const draw = (stamp: number) => {
    request = requestAnimationFrame(draw);
    // About 30 pictures a second: smooth for something slow, and light work.
    const passed = stamp - last;
    if (passed < 30 || document.hidden || !innerWidth || !innerHeight) return;
    last = stamp;
    const want = look();
    if (want.moving) time += Math.min(passed, 100) / 1000;

    let changing = false;
    now.forEach((from, i) => {
      const to = want.palette[i] ?? from;
      now[i] = from.map((v, n) => {
        const gap = (to[n] ?? v) - v;
        if (Math.abs(gap) > 0.004) changing = true;
        return v + gap * 0.06;
      }) as Colour;
    });

    let n = 0;
    for (const [element, amount] of panels) {
      if (n === MOST) break;
      const r = element.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      boxes.set([r.left, r.top, r.width, r.height], n * 4);
      vivid[n++] = amount;
    }
    const scale = Math.min(window.devicePixelRatio || 1, 1.5);
    const w = Math.round(innerWidth * scale);
    const h = Math.round(innerHeight * scale);
    // When still, draw again only if something changed.
    const state = [w, h, want.background, n, boxes.subarray(0, n * 4).join(), vivid.join()].join("|");
    if (!want.moving && !changing && state === drawn) return;
    drawn = state;

    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const fw = Math.ceil(innerWidth / 2);
    const fh = Math.ceil(innerHeight / 2);
    if (small.w !== fw || small.h !== fh) {
      small = { w: fw, h: fh };
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, fw, fh, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    }

    gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
    gl.viewport(0, 0, fw, fh);
    gl.useProgram(fieldPass);
    gl.uniform2f(at(fieldPass, "uSize"), fw, fh);
    gl.uniform1f(at(fieldPass, "uTime"), time);
    gl.uniform3fv(at(fieldPass, "uA"), now[0]);
    gl.uniform3fv(at(fieldPass, "uB"), now[1]);
    gl.uniform3fv(at(fieldPass, "uC"), now[2]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, w, h);
    gl.useProgram(glassPass);
    gl.uniform2f(at(glassPass, "uSize"), innerWidth, innerHeight);
    gl.uniform1f(at(glassPass, "uScale"), scale);
    gl.uniform1f(at(glassPass, "uTime"), time);
    gl.uniform1f(at(glassPass, "uOutside"), want.background === "Glow" ? 0.2 + want.bass * 0.05 : 0);
    const breath = 0.07 + 0.03 * Math.sin((time * Math.PI * 2) / 12);
    gl.uniform1f(at(glassPass, "uDots"), want.background === "Dots" ? breath : 0);
    gl.uniform1f(at(glassPass, "uBass"), want.bass);
    gl.uniform2f(at(glassPass, "uPointer"), pointer.x, pointer.y);
    gl.uniform1i(at(glassPass, "uCount"), n);
    gl.uniform4fv(at(glassPass, "uBox"), boxes);
    gl.uniform1fv(at(glassPass, "uVivid"), vivid);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };
  request = requestAnimationFrame(draw);

  const lost = () => {
    cancelAnimationFrame(request);
    setReady(false);
  };
  canvas.addEventListener("webglcontextlost", lost);
  setReady(true);
  return () => {
    cancelAnimationFrame(request);
    canvas.removeEventListener("webglcontextlost", lost);
    window.removeEventListener("pointermove", point);
    setReady(false);
  };
}

/** Picks the glass colours from a cover, keeping the accent colour in charge. */
export async function paletteOf(url: string): Promise<Palette> {
  const image = new Image();
  image.crossOrigin = "anonymous";
  image.src = url;
  await image.decode();
  const size = 24;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const c = canvas.getContext("2d", { willReadFrequently: true });
  if (!c) return ACCENT_PALETTE;
  c.drawImage(image, 0, 0, size, size);
  const { data } = c.getImageData(0, 0, size, size);
  // The most colourful tones, grouped by hue.
  const groups = Array.from({ length: 12 }, () => ({ weight: 0, r: 0, g: 0, b: 0 }));
  for (let i = 0; i < data.length; i += 4) {
    const [r = 0, g = 0, b = 0] = [...data.subarray(i, i + 3)].map((v) => v / 255);
    const high = Math.max(r, g, b);
    const range = high - Math.min(r, g, b);
    if (range < 0.12) continue;
    const turn =
      high === r ? ((g - b) / range + 6) % 6 : high === g ? (b - r) / range + 2 : (r - g) / range + 4;
    const group = groups[Math.floor(turn * 2) % 12];
    if (!group) continue;
    group.weight += range;
    group.r += r * range;
    group.g += g * range;
    group.b += b * range;
  }
  groups.sort((x, y) => y.weight - x.weight);
  const tone = (i: number, strength: number, plain: Colour): Colour => {
    const g = groups[i];
    if (!g || g.weight < 4) return plain;
    const top = Math.max(g.r, g.g, g.b);
    return [(g.r / top) * strength, (g.g / top) * strength, (g.b / top) * strength];
  };
  const mix = (x: Colour, y: Colour, part: number): Colour => [
    x[0] + (y[0] - x[0]) * part,
    x[1] + (y[1] - x[1]) * part,
    x[2] + (y[2] - x[2]) * part,
  ];
  const [a, b, light] = ACCENT_PALETTE;
  return [mix(a, tone(0, 0.8, a), 0.4), tone(0, 0.62, b), mix(light, tone(1, 0.95, light), 0.55)];
}
