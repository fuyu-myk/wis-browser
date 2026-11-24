import type { SceneSource } from '@/features/scenes/lib/renderer'
import { createStarfield, LETTERS } from '@/features/scenes/lib/starfield'

/**
 * The real sky over the time zone's place, turning a minute a second, as if the sun were switched off: the bright
 * stars placed by the starfield, the Milky Way from galactic coordinates, and hills and pines along the horizon.
 * Options: facing (slot 0), constellation figures and names (slot 1).
 */
export const NIGHT_SKY: SceneSource = {
  ramps: [' ·+*', ' .·:', LETTERS, ' .^A#'],
  prepare: () => createStarfield(),
  glsl: `
float hill(float x) {
  return 0.015 + 0.03 * fbm(vec2(x * 2.5, 1.0)) + 0.012 * sin(x * 5.0 + 1.0);
}

float pine(float col, float rows) {
  float lot = floor(col / 5.0);
  float best = 0.0;
  for (float i = -1.0; i <= 1.0; i += 1.0) {
    float l = lot + i;
    if (hash11(l * 4.7 + 2.0) < 0.55) continue;
    float h = rows * (0.025 + 0.07 * hash11(l * 1.3) * hash11(l + 9.0));
    float centre = l * 5.0 + 2.0 + floor(hash11(l + 5.0) * 2.0);
    best = max(best, h - abs(col - centre) * 1.4);
  }
  return best;
}

float blob(float l, float b, float l0, float b0, float r) {
  float dl = l - l0;
  dl -= 6.2831853 * floor((dl + 3.1415927) / 6.2831853);
  return exp(-(dl * dl + (b - b0) * (b - b0)) / (r * r));
}

// The Milky Way at galactic longitude l and latitude b (radians); the centre, in Sagittarius, is at l = 0.
vec3 milkyWay(float l, float b) {
  float near = exp(-l * l / 0.9);
  float width = 0.13 + 0.09 * near;
  float band = exp(-b * b / (width * width)) * (0.3 + 0.7 * near + 0.25 * exp(-pow(l - 1.4, 2.0) / 0.4));
  float bulge = exp(-(l * l / 0.08 + b * b / 0.025));
  // The Great Rift, dark dust from Cygnus down to Sagittarius.
  float rift = exp(-pow((b - 0.015) / 0.03, 2.0)) * smoothstep(0.05, 0.3, l) * smoothstep(1.5, 1.1, l);
  float clumps = fbm(vec2(l * 9.0, b * 14.0));
  float v = band * (0.45 + 0.9 * clumps) * (1.0 - 0.75 * rift) + bulge * (0.6 + 0.6 * clumps);
  vec3 base = mix(vec3(0.5, 0.62, 0.98), vec3(1.0, 0.84, 0.62), clamp(near * 0.75 + bulge, 0.0, 1.0));
  // Colour drifts along the band: blue star clouds, warmer and rosier stretches.
  float hue = fbm(vec2(l * 2.6 + 4.0, b * 5.0));
  base = mix(base, vec3(0.45, 0.72, 1.0), smoothstep(0.52, 0.7, hue) * 0.65);
  base = mix(base, vec3(1.0, 0.62, 0.72), smoothstep(0.52, 0.7, 1.0 - hue) * 0.4);
  // Glowing hydrogen: Lagoon and Trifid, Eagle and Omega, Gamma Cygni, North America, Carina.
  float neb = blob(l, b, 0.105, -0.021, 0.055) + blob(l, b, 0.28, 0.0, 0.05) + blob(l, b, 1.36, 0.035, 0.06)
    + blob(l, b, 1.494, -0.012, 0.055) + blob(l, b, -1.265, -0.01, 0.07);
  // Rho Ophiuchi above the centre: gold and blue dust.
  float rho = blob(l, b, -0.12, 0.29, 0.08);
  return base * v + vec3(1.0, 0.28, 0.45) * neb * (0.5 + 0.9 * clumps)
    + mix(vec3(1.0, 0.72, 0.3), vec3(0.35, 0.55, 1.0), smoothstep(0.35, 0.65, clumps)) * rho * 0.55;
}

vec3 starColour(float g) {
  vec3 c = mix(vec3(0.7, 0.8, 1.0), vec3(1.0, 0.97, 0.92), smoothstep(0.0, 0.35, g));
  return mix(c, vec3(1.0, 0.68, 0.45), smoothstep(0.45, 0.9, g));
}

// uVec: facing azimuth, rows per radian, horizon row. uMat turns view directions to galactic coordinates.
vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  float hy = uVec.z, perRad = uVec.y;
  float x = cell.x / grid.x;
  float groundRow = hy - hill(x) * grid.y;
  float tree = pine(cell.x, grid.y);
  if (cell.y + 0.5 > groundRow - tree) {
    ramp = 3;
    float below = clamp((cell.y + 0.5 - groundRow) / max(1.0, grid.y - groundRow), 0.0, 1.0);
    back = mix(vec3(0.01, 0.013, 0.024), vec3(0.003, 0.004, 0.009), below);
    float h = hash21(cell);
    if (cell.y + 0.5 < groundRow && h > 0.45) return vec4(0.04, 0.055, 0.08, h > 0.85 ? 0.8 : 0.55);
    if (abs(cell.y + 0.5 - groundRow) < 1.0 && h > 0.6) return vec4(0.06, 0.08, 0.12, 0.3);
    return vec4(0.0);
  }
  float alt = (hy - cell.y - 0.5) / perRad;
  float az = uVec.x + (cell.x + 0.5 - grid.x * 0.5) * (7.0 / 12.0) / perRad;
  vec3 dir = vec3(cos(alt) * sin(az), cos(alt) * cos(az), sin(alt));
  vec3 g = uMat * dir;
  float l = atan(g.y, g.x), b = asin(clamp(g.z, -1.0, 1.0));
  vec3 mw = milkyWay(l, b) * smoothstep(-0.02, 0.2, alt);
  float up = clamp(alt / 1.1, 0.0, 1.0);
  vec3 sky = mix(vec3(0.035, 0.05, 0.09), vec3(0.01, 0.014, 0.03), sqrt(up));
  sky += vec3(0.02, 0.03, 0.015) * exp(-alt / 0.12);
  vec4 s = texelFetch(uCells, ivec2(cell - uOrigin), 0);
  back = sky + mw * 0.26 + vec3(0.9, 0.93, 1.0) * s.a * 0.45;
  if (s.b > 0.99) {
    ramp = 2;
    return vec4(0.5, 0.58, 0.75, ceil(s.g * 255.0 * 64.0 / ${LETTERS.length}.0) / 63.0);
  }
  if (s.r > 0.0) {
    ramp = 0;
    float twinkle = 1.0 + 0.18 * sin(t * (2.0 + 3.0 * hash21(cell)) + hash21(cell) * 40.0) * smoothstep(0.6, 0.0, alt);
    return vec4(starColour(s.g) * (0.55 + 0.6 * s.r), clamp((0.27 + 0.73 * s.r) * twinkle, 0.0, 1.0));
  }
  if (s.b > 0.3) { ramp = 1; return vec4(0.3, 0.38, 0.55, 0.6); }
  float dust = length(mw) * noise(cell * 0.9) * (0.4 + 0.8 * hash21(cell));
  if (dust > 0.45) { ramp = 1; return vec4(mw * 0.75 + 0.04, min(0.75, dust * 0.6)); }
  return vec4(0.0);
}
`,
}
