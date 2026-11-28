import type { SceneSource } from '@/features/scenes/lib/renderer'

/** The glyphs weather draws with, each followed by the ones to use when a scene's ramps lack it. */
const GLYPHS: Readonly<Record<string, readonly string[]>> = {
  STREAK: ['|'],
  DROP: [':', "'", '.'],
  FLAKE: ['*'],
  FLECK: ['+', '*'],
  SPECK: ['.'],
  BOLT: ['|'],
  LEFT: ['/', '|'],
  RIGHT: ['\\', '|'],
}

/** The ramp holding the first of `wanted` that any ramp has, and the brightness that draws it. */
export function glyphIn(ramps: readonly string[], wanted: readonly string[]): [number, number] {
  for (const glyph of wanted) {
    const ramp = ramps.slice(0, 4).findIndex((r) => [...r].indexOf(glyph) > 0)
    if (ramp < 0) continue
    const n = [...ramps[ramp]].length
    const i = [...ramps[ramp]].indexOf(glyph)
    const lo = Math.ceil((i * 64) / n)
    const hi = Math.min(Math.ceil(((i + 1) * 64) / n) - 1, 63)
    return [ramp, Math.floor((lo + hi) / 2) / 63]
  }
  throw new Error(`no ramp has any of ${wanted.join(' ')}`)
}

const HELPERS = `
const float WX_EPOCH = 6.0;
vec2 wxCell, wxGrid;
float wxT, wxG, wxWet, wxF, wxBx, wxSeed;
bool wxBoltOn;

void wxSetup(vec2 cell, vec2 grid, float t) {
  wxCell = cell;
  wxGrid = grid;
  wxT = t;
  wxG = 0.0;
  wxWet = 0.0;
  wxF = 0.0;
  wxBoltOn = false;
  if (uWeather.x < 0.0) return;
  wxWet = max(max(uWeather.z, uWeather.w), uStorm);
  wxG = clamp(0.8 * smoothstep(0.5, 1.0, uWeather.x) + 0.6 * wxWet, 0.0, 1.0);
  if (uStorm <= 0.0) return;
  float e = floor(t / WX_EPOCH), h = hash11(e * 7.13 + 1.7);
  if (h > 0.6 * uStorm) return;
  float k = t - e * WX_EPOCH - fract(h * 97.3) * (WX_EPOCH - 0.6);
  if (k < 0.0 || k > 0.6) return;
  wxF = k < 0.08 ? 1.0 : k < 0.16 ? 0.3 : k < 0.26 ? 0.8 : 0.6 * exp(-(k - 0.26) * 9.0);
  wxSeed = e;
  wxBx = floor(grid.x * (0.12 + 0.76 * fract(h * 31.7)));
  wxBoltOn = k < 0.26 && fract(h * 53.1) < 0.7;
}

float wxClear() { return 1.0 - wxG; }
float wxSun() { return 1.0 - 0.8 * wxG; }
float wxGlow() {
  if (wxF <= 0.0) return 0.0;
  float d = (wxCell.x - wxBx) / (0.22 * wxGrid.x);
  return wxF * (0.25 + 0.75 * exp(-d * d));
}

vec3 wxSky(vec3 c, vec2 p) {
  if (wxG <= 0.0 && wxF <= 0.0) return c;
  float l = mix(dot(c, vec3(0.3, 0.59, 0.11)), 0.05 + 0.5 * daylight(), 0.6);
  float deck = noise(p * vec2(2.5, 8.0) + vec2(wxT * 0.02, 0.0));
  vec3 grey = l * vec3(0.93, 0.96, 1.02) * (1.0 - 0.4 * wxWet) * (0.85 + 0.3 * deck);
  return mix(c, grey, 0.9 * wxG) + wxGlow() * vec3(0.26, 0.27, 0.36);
}

vec3 wxCloud(vec3 c) {
  if (wxG <= 0.0 && wxF <= 0.0) return c;
  float l = dot(c, vec3(0.3, 0.59, 0.11));
  vec3 grey = l * vec3(0.92, 0.95, 1.0) * (1.0 - 0.2 * wxG - 0.4 * wxWet);
  return mix(c, grey, 0.8 * wxG) + wxGlow() * vec3(0.38, 0.39, 0.5);
}

float wxBoltX(float row) {
  float k = floor(row / 2.0);
  float a = hash21(vec2(k * 1.7, wxSeed * 3.1)), b = hash21(vec2(k * 1.7 + 1.7, wxSeed * 3.1));
  return floor(wxBx + (hash11(wxSeed * 1.37) - 0.5) * 0.6 * row + 6.0 * (mix(a, b, fract(row / 2.0)) - 0.5) + 0.5);
}

bool wxBolt(inout vec4 g, inout int ramp) {
  if (!wxBoltOn || uFine > 1.5) return false;
  float a = wxBoltX(wxCell.y), b = wxBoltX(wxCell.y + 1.0);
  if (wxCell.x < min(a, b) || wxCell.x > max(a, b)) return false;
  ramp = b < a ? WX_LEFT_R : b > a ? WX_RIGHT_R : WX_BOLT_R;
  g = vec4(0.92, 0.93, 1.0, b < a ? WX_LEFT : b > a ? WX_RIGHT : WX_BOLT);
  return true;
}

float wxDrop(float col, float speed, float period, float len, float density, float seed) {
  float v = wxCell.y + 0.5 - wxT * speed + hash11(col * 0.731 + seed) * period;
  float lane = floor(v / period);
  float h = hash21(vec2(col + seed * 17.0, lane));
  if (h >= density) return 0.0;
  float p = v - lane * period - fract(h * 61.3) * (period - len);
  return p >= 0.0 && p < len ? 0.3 + 0.7 * p / len : 0.0;
}

void wxFall(inout vec4 g, inout int ramp, vec3 back) {
  float day = 0.45 + 0.55 * daylight();
  vec3 lit = back * 0.35 + wxGlow() * 0.5;
  float rain = uWeather.z;
  if (rain > 0.0) {
    float near = wxDrop(wxCell.x, 34.0, 24.0, 2.0 + 3.0 * rain, 0.45 * rain, 0.0);
    if (near > 0.0) {
      ramp = WX_STREAK_R;
      g = vec4(back + lit + vec3(0.09, 0.1, 0.13) * day * near, WX_STREAK);
      return;
    }
    float far = wxDrop(wxCell.x, 22.0, 14.0, 1.0 + 1.5 * rain, 0.35 * rain, 5.0);
    if (far > 0.0) {
      ramp = WX_DROP_R;
      g = vec4(back + lit * 0.6 + vec3(0.06, 0.07, 0.09) * day * far, WX_DROP);
      return;
    }
  }
  float snow = uWeather.w;
  if (snow <= 0.0) return;
  vec3 white = vec3(0.85, 0.88, 0.94) * (0.3 + 0.7 * daylight()) + lit;
  float sway = 1.4 * sin(wxCell.y * 0.19 + wxT * 0.8) + 0.8 * sin(wxT * 0.23);
  float col = floor(wxCell.x + 0.5 - sway);
  if (wxDrop(col, 4.2, 9.0, 1.0, 0.5 * snow, 9.0) > 0.0) {
    bool big = hash11(col * 3.1 + 0.4) > 0.45;
    ramp = big ? WX_FLAKE_R : WX_FLECK_R;
    g = vec4(white, big ? WX_FLAKE : WX_FLECK);
    return;
  }
  col = floor(wxCell.x + 0.5 - 0.6 * sway);
  if (wxDrop(col, 2.6, 6.0, 1.0, 0.45 * snow, 13.0) > 0.0) {
    ramp = WX_SPECK_R;
    g = vec4(mix(back, white, 0.6), WX_SPECK);
  }
}

vec3 wxDull(vec3 c) {
  return mix(c, vec3(dot(c, vec3(0.3, 0.59, 0.11))), 0.25 * wxG) + wxGlow() * vec3(0.06, 0.065, 0.08);
}
`

const SCENE = `
vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  wxSetup(cell, grid, t);
  vec4 g = view(cell, grid, t, ramp, back);
  if (uWeather.x < 0.0) return g;
  back = wxDull(back);
  g.rgb += wxGlow() * 0.1;
  if (uFine < 1.5) wxFall(g, ramp, back);
  return g;
}
`

/**
 * Draws live weather into a landmark scene whose code defines `view` in place of `scene`. Its own sky calls
 * `wxSky` (and `wxCloud` for clouds) on its colours, hides the sun and stars by `wxClear()` and `wxG`, dims direct
 * sunlight by `wxSun()`, and lets `wxBolt` draw lightning behind everything else; rain and snow fall in front.
 * With no reading, as in a still frame, the scene draws exactly as without weather.
 */
export function withWeather(source: SceneSource): SceneSource {
  const glyphs = Object.entries(GLYPHS).map(([name, wanted]) => {
    const [ramp, a] = glyphIn(source.ramps, wanted)
    return `const int WX_${name}_R = ${ramp};\nconst float WX_${name} = ${a.toFixed(6)};`
  })
  return { ...source, glsl: `\n${glyphs.join('\n')}\n${HELPERS}${source.glsl}${SCENE}` }
}
