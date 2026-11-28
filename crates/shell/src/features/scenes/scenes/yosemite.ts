import type { SceneSource } from '@/features/scenes/lib/renderer'
import { withWeather } from '@/features/scenes/lib/weather'

/**
 * Yosemite Valley from Tunnel View at the place's own time: El Capitan, Half Dome and Bridalveil Fall, with snow by
 * the date, trees that turn with the season, alpenglow at sunset and climbers' headlamps after dark.
 * Options: season, waterfall, valley mist and headlamps, each Auto by default.
 */
export const YOSEMITE: SceneSource = withWeather({
  fine: 3,
  ramps: [' .:|!', ' .+*', ' .:^A', ' .-~=o%'],
  glsl: `
const float PI = 3.14159265;
const float CA = 7.0 / 12.0;
const float HZ = 0.62;
const float K = 1.6;
const float FACE = 1.309;
const float FX = 0.333;
const float LIP = 0.64;
const float HDX = -0.0315;
const float HDY = 0.405;
const float HDM = 0.9;

vec3 SUN; vec3 SUNC; vec3 AMB; vec2 SUNP;
float ALT; float H0; float FRONT; float BEHIND; float AFTER; float PX;
float NIGHT; float TIME; float HSNOW; float MONTH; float SNOW; float FLOW; float ICE; float GUST; float WINT;

float mdist(float m, float c) { float d = abs(m - c); return min(d, 12.0 - d); }
vec3 nrm(float az, float up) { float a = radians(az); return normalize(vec3(sin(a), cos(a), up)); }

void setup(float t) {
  ALT = uSun.x;
  TIME = t;
  NIGHT = 1.0 - smoothstep(-0.2, -0.06, ALT);
  float az = uSun.y;
  SUN = vec3(cos(ALT) * sin(az), cos(ALT) * cos(az), sin(ALT));
  float rel = mod(az - FACE + PI, 2.0 * PI) - PI;
  FRONT = 1.0 - smoothstep(0.9, 1.3, abs(rel));
  BEHIND = smoothstep(1.3, 2.1, abs(rel));
  float dec = -0.4091 * cos(6.2832 * (uYear + 0.0274));
  float azr = acos(clamp(sin(dec) / 0.7912, -1.0, 1.0));
  SUNP = vec2(-0.06 + (az - azr) * K * 0.9, HZ - ALT * K);
  SUNC = mix(vec3(1.0, 0.44, 0.42), vec3(1.0, 0.55, 0.37), smoothstep(0.0, 0.045, ALT));
  SUNC = mix(SUNC, vec3(1.0, 0.78, 0.52), smoothstep(0.04, 0.16, ALT));
  SUNC = mix(SUNC, vec3(1.0, 0.96, 0.9), smoothstep(0.16, 0.5, ALT));
  SUNC *= smoothstep(-0.045, 0.0, ALT) * (1.0 + 0.25 * exp(-ALT * ALT / 0.002)) * wxSun();
  H0 = mix(0.1, 0.2, smoothstep(-0.4, 0.4, SUN.x));
  AFTER = BEHIND * smoothstep(-0.11, -0.035, ALT) * (1.0 - smoothstep(-0.02, 0.01, ALT)) * wxClear();
  AMB = mix(vec3(0.075, 0.085, 0.14), vec3(0.15, 0.16, 0.28), smoothstep(-0.2, -0.08, ALT));
  AMB = mix(AMB, vec3(0.34, 0.34, 0.48), smoothstep(-0.08, 0.0, ALT));
  AMB = mix(AMB, vec3(0.36, 0.4, 0.48), smoothstep(0.0, 0.3, ALT));
  AMB = mix(AMB, vec3(0.42, 0.33, 0.48), BEHIND * smoothstep(-0.06, 0.0, ALT) * (1.0 - smoothstep(0.06, 0.16, ALT)) * 0.8);
  float yr = uYear;
  float s = floor(uOpts.x * 4.0 + 0.5);
  if (s > 0.5) yr = s < 1.5 ? 0.3 : s < 2.5 ? 0.55 : s < 3.5 ? 0.83 : 0.08;
  MONTH = yr * 12.0;
  SNOW = 1.0 - smoothstep(1.0, 2.0, mdist(MONTH, 1.0));
  HSNOW = max(1.0 - smoothstep(4.8, 6.8, MONTH), smoothstep(9.8, 11.0, MONTH));
  WINT = 1.0 - smoothstep(1.5, 3.0, mdist(MONTH, 0.7));
  FLOW = 0.08 + 0.92 * smoothstep(1.8, 4.0, MONTH) * (1.0 - smoothstep(6.0, 7.8, MONTH)) + 0.18 * SNOW;
  ICE = 1.0 - smoothstep(0.6, 1.3, mdist(MONTH, 0.9));
  float w = floor(uOpts.y * 3.0 + 0.5);
  if (w > 0.5) { FLOW = w < 1.5 ? 0.08 : w < 2.5 ? 1.0 : 0.3; ICE = w > 2.5 ? 1.0 : 0.0; }
  GUST = 0.55 + 0.45 * noise(vec2(t * 0.12, 7.3));
}

vec3 skyCol(vec2 q) {
  float e = (HZ - q.y) / K;
  float g = smoothstep(0.05, 0.29, e);
  vec3 zen = mix(vec3(0.006, 0.01, 0.028), vec3(0.06, 0.07, 0.19), smoothstep(-0.22, -0.06, ALT));
  zen = mix(zen, vec3(0.15, 0.32, 0.6), smoothstep(-0.06, 0.22, ALT));
  vec3 hor = mix(vec3(0.05, 0.065, 0.11), vec3(0.2, 0.19, 0.33), smoothstep(-0.22, -0.06, ALT));
  hor = mix(hor, vec3(0.56, 0.68, 0.8), smoothstep(-0.03, 0.22, ALT));
  vec3 c = mix(hor, zen, g);
  c = mix(c, mix(vec3(0.42, 0.36, 0.56), vec3(0.2, 0.22, 0.44), g), BEHIND * smoothstep(-0.05, 0.0, ALT) * (1.0 - smoothstep(0.06, 0.18, ALT)) * 0.55);
  float sh = max(-ALT, 0.0) * 0.9;
  float belt = smoothstep(sh - 0.01, sh + 0.05, e) * (1.0 - smoothstep(sh + 0.07, sh + 0.2, e));
  float warm = BEHIND * exp(-(ALT + 0.015) * (ALT + 0.015) / 0.005);
  c = mix(c, vec3(0.86, 0.6, 0.62), warm * belt * 0.75);
  c = mix(c, vec3(0.16, 0.18, 0.3), BEHIND * (1.0 - smoothstep(-0.04, 0.0, ALT)) * smoothstep(-0.15, -0.06, ALT) * (1.0 - smoothstep(sh - 0.03, sh + 0.01, e)) * 0.6);
  c = mix(c, vec3(0.95, 0.74, 0.6), BEHIND * (1.0 - smoothstep(0.04, 0.18, ALT)) * smoothstep(-0.02, 0.03, ALT) * (1.0 - g) * 0.45);
  float dx = q.x - SUNP.x;
  float arch = FRONT * smoothstep(-0.2, -0.05, ALT) * (1.0 - smoothstep(0.06, 0.3, ALT)) * exp(-dx * dx / 0.25) * (1.0 - 0.7 * g);
  c = mix(c, mix(vec3(0.85, 0.32, 0.18), vec3(1.0, 0.68, 0.38), smoothstep(-0.08, 0.04, ALT)), arch * 0.75);
  c = wxSky(c, q);
  float d = length(q - SUNP);
  c += mix(SUNC, vec3(1.0, 0.9, 0.75), 0.2) * FRONT * smoothstep(-0.06, 0.0, ALT) * wxClear() * (exp(-d * d / 0.0012) * 0.4 + exp(-d / 0.12) * 0.22);
  return c;
}

vec3 lightAt(vec3 n, float elev, float jit) {
  float need = mix(H0, -0.035, elev) + jit;
  float lit = smoothstep(need - 0.02, need + 0.02, ALT);
  vec3 c = SUNC * clamp(dot(n, SUN) * 0.85 + 0.15, 0.0, 1.0) * lit * 1.15;
  c += vec3(0.85, 0.42, 0.55) * AFTER * smoothstep(0.4, 1.0, elev) * clamp(0.5 - n.x, 0.0, 1.0) * 0.6;
  return c + AMB * (0.75 + 0.25 * n.z);
}

vec3 leafCol(float m, out float leaf, out float bloom) {
  m = mod(m, 12.0);
  leaf = smoothstep(2.7, 3.5, m) * (1.0 - smoothstep(10.5, 11.1, m));
  bloom = smoothstep(3.1, 3.4, m) * (1.0 - smoothstep(4.4, 4.9, m));
  vec3 c = mix(vec3(0.36, 0.48, 0.22), vec3(0.12, 0.21, 0.08), smoothstep(4.0, 5.3, m));
  c = mix(c, vec3(0.62, 0.46, 0.1), smoothstep(8.8, 9.5, m));
  return mix(c, vec3(0.62, 0.27, 0.08), smoothstep(9.8, 10.6, m));
}

float lerp8(vec2 P[8], float x) {
  float y = P[0].y;
  for (int i = 0; i < 7; i++) {
    if (x > P[i].x) y = mix(P[i].y, P[i + 1].y, clamp((x - P[i].x) / (P[i + 1].x - P[i].x), 0.0, 1.0));
  }
  return y;
}
float jag(float x, float a, float s) { return a * (noise(vec2(x * s, s * 0.37)) - 0.5); }

const vec2 HILL[8] = vec2[8](vec2(-1.2, 0.3), vec2(-0.75, 0.4), vec2(-0.663, 0.462), vec2(-0.576, 0.524),
  vec2(-0.4965, 0.602), vec2(-0.4005, 0.663), vec2(-0.18, 0.74), vec2(0.8, 1.05));
const vec2 LBUT[8] = vec2[8](vec2(0.1, 0.86), vec2(0.115, 0.775), vec2(0.13, 0.725), vec2(0.178, 0.56),
  vec2(0.2, 0.515), vec2(0.222, 0.497), vec2(0.29, 0.51), vec2(0.3285, 0.64));
const vec2 RBLK[8] = vec2[8](vec2(0.3285, 0.86), vec2(0.34, 0.6), vec2(0.3525, 0.593), vec2(0.4785, 0.551),
  vec2(0.576, 0.517), vec2(0.61, 0.452), vec2(0.639, 0.412), vec2(1.2, 0.395));
const vec2 SENT[8] = vec2[8](vec2(-0.3, 0.62), vec2(-0.2, 0.585), vec2(-0.1, 0.55), vec2(-0.02, 0.522),
  vec2(0.04, 0.502), vec2(0.1, 0.49), vec2(0.21, 0.474), vec2(0.4, 0.47));

float elTop(float x) {
  return 0.232 + 0.086 * pow(smoothstep(-0.52, -0.31, x), 1.3) - 0.008 * (1.0 - smoothstep(-1.0, -0.75, x)) + jag(x, 0.0025, 170.0);
}
float elEdge(float y) {
  return -0.3105 + 0.006 * smoothstep(0.318, 0.427, y) + 0.056 * smoothstep(0.425, 0.495, y)
    + 0.039 * smoothstep(0.5, 0.63, y) + 0.07 * smoothstep(0.61, 0.74, y);
}
float hillTop(float x) { return lerp8(HILL, x) + jag(x, 0.008, 60.0) + jag(x, 0.005, 240.0); }
float floorTop(float x) {
  return 0.71 + 0.023 * (1.0 - smoothstep(-0.14, -0.09, x)) + 0.065 * smoothstep(0.07, 0.13, x)
    - 0.06 * smoothstep(0.38, 0.53, x) - 0.06 * smoothstep(0.53, 0.68, x) - 0.035 * smoothstep(0.68, 0.8, x)
    - 0.03 * smoothstep(0.8, 1.1, x) + jag(x, 0.006, 90.0) + jag(x, 0.005, 260.0);
}
float lbTop(float x) { return x < 0.1 || x > 0.3285 ? 1.0 : lerp8(LBUT, x) + jag(x, 0.004, 200.0); }
float rbTop(float x) { return x < 0.3285 ? 1.0 : lerp8(RBLK, x) + jag(x, 0.003, 180.0); }
float mcTop(float x) {
  if (x < 0.22) return 1.0;
  return 0.373 + 8.8 * pow(max(0.3735 - x, 0.0), 1.54) + 0.018 * smoothstep(0.375, 0.44, x)
    + 0.012 * exp(-pow((x - 0.475) / 0.007, 2.0)) - 0.026 * exp(-pow((x - 0.49) / 0.012, 2.0))
    + 0.031 * smoothstep(0.5, 0.63, x) + jag(x, 0.004, 120.0);
}
float sentTop(float x) { return lerp8(SENT, x) + jag(x, 0.012, 35.0) + jag(x, 0.005, 150.0); }
float cloudsRest(float x) {
  float d = x + 0.186;
  return 0.414 + (d < 0.0 ? -0.25 * d : 0.5 * d) + jag(x, 0.01, 30.0) + jag(x, 0.004, 110.0);
}
float hdTop(float x) {
  float ridge = cloudsRest(x);
  float u = (x - HDX) / HDM;
  float e = abs(u - 0.025) / 0.07;
  float dome = e < 0.9 ? 0.06 * (1.0 - sqrt(1.0 - e * e)) : 0.0338 + (e - 0.9) * 0.07 * 1.1;
  float cut = 0.006 + (-0.004 - u) * 2.8;
  return min(ridge, HDY + max(dome, cut) * HDM);
}

vec4 rock(vec2 q, float depth, float elev, vec3 n, float haze, float sc, float seed, float trees, float hs, float h, inout int ramp, inout vec3 back) {
  float rib = noise(vec2(q.x * 14.0 * sc + seed, q.y * 1.3 * sc));
  float wv = noise(vec2(q.y * 9.0 * sc + seed, q.x * 3.0));
  float v = 0.55 * noise(vec2(q.x * 38.0 * sc + seed + wv * 1.5, q.y * 2.2 * sc))
    + 0.45 * noise(vec2(q.x * 120.0 * sc + seed, q.y * 7.0 * sc + wv * 2.0));
  float p = noise(vec2(q.x * 8.0 * sc + seed, q.y * 7.0 * sc));
  float ledge = noise(vec2(q.x * 30.0 * sc + seed, q.y * 110.0 * sc));
  vec3 alb = vec3(0.56, 0.54, 0.5) * (0.8 + 0.2 * rib + 0.14 * p) * (1.0 - 0.16 * smoothstep(0.55, 0.85, v))
    * (1.0 + 0.06 * smoothstep(0.7, 0.85, ledge));
  float tp = smoothstep(0.74, 0.84, noise(vec2(q.x * 120.0 * sc + seed, q.y * 85.0 * sc)) + 0.5 * trees * (p - 0.2) - 0.3 * (1.0 - trees));
  tp = max(tp, smoothstep(0.75, 0.95, trees) * 0.85);
  alb = mix(alb, mix(vec3(0.085, 0.155, 0.095), vec3(0.05, 0.095, 0.075), WINT), tp * 0.6);
  float sn = max(SNOW, hs) * max(smoothstep(0.78 - 0.25 * hs, 0.9 - 0.25 * hs, ledge + 0.15 * tp + 0.1 * p) * (0.3 + 0.5 * elev),
    1.0 - smoothstep(0.006, 0.03 + 0.03 * hs, depth));
  alb = mix(alb, vec3(0.92, 0.94, 0.98), sn * 0.42);
  vec3 col = alb * lightAt(n, elev, 0.014 * (p - 0.5) + 0.01 * (rib - 0.5)) * (0.86 + 0.18 * elev);
  back = mix(col, skyCol(vec2(q.x, q.y - depth - 0.02)), haze);
  if (uFine > 1.5) return vec4(0.0);
  float fade = smoothstep(0.0, 1.5 * PX, depth) * clamp(1.0 - 2.2 * haze, 0.25, 1.0);
  if (sn > 0.55 && h < 0.22) { ramp = 3; return vec4(mix(back, vec3(1.0), 0.25) * 1.1, 0.35 * fade); }
  if (tp > 0.5) { ramp = 2; return vec4(back * 1.35 + 0.006, 0.66 * fade); }
  if (v > 0.62 && h < 0.75) { ramp = 0; return vec4(back * mix(0.86, 1.5, NIGHT), (v > 0.74 ? 0.7 : 0.5) * fade); }
  if (ledge > 0.8 && h < 0.4 && sn < 0.2) { ramp = 3; return vec4(back * 1.12, 0.35 * fade); }
  if (h < 0.1) { ramp = 0; return vec4(back * 1.15 + 0.008, 0.3 * fade); }
  return vec4(0.0);
}

vec4 forest(vec2 q, float depth, float far, float elev, float h, inout int ramp, inout vec3 back) {
  float grove = noise(vec2(q.x * 14.0, q.y * 22.0));
  float dmask = smoothstep(0.5, 0.85, noise(vec2(q.x * 18.0 + 5.0, q.y * 30.0))) * (1.0 - 0.6 * far);
  float leaf, bloom;
  vec3 lc = leafCol(MONTH + (grove - 0.5) * 0.8, leaf, bloom);
  vec3 dc = mix(vec3(0.2, 0.17, 0.15), lc, leaf);
  vec3 con = mix(vec3(0.085, 0.155, 0.095), vec3(0.05, 0.095, 0.075), WINT);
  vec3 alb = mix(con, dc * 0.75, dmask * 0.5) * (0.78 + 0.4 * grove);
  alb = mix(alb, vec3(0.62, 0.66, 0.72), SNOW * (0.22 + 0.2 * grove));
  vec3 L = lightAt(vec3(-0.25, 0.0, 0.97), elev, 0.0);
  vec3 haze = mix(skyCol(vec2(q.x, 0.3)), AMB * 0.6, 0.4);
  back = mix(alb * L, haze, far * 0.4);
  back += vec3(0.012, 0.028, 0.016) * (1.0 - smoothstep(0.05, 0.25, ALT)) * (1.0 - NIGHT);
  float fade = smoothstep(0.0, 1.2 * PX, depth);
  float pick = fract(h * 13.7);
  if (h > 0.62) return vec4(0.0);
  float gust = max(sin(q.x * 9.0 - TIME * 0.6 + q.y * 14.0) * sin(q.x * 3.1 + TIME * 0.21), 0.0) * GUST * (1.0 - far);
  L *= 1.0 + 0.35 * gust;
  if (pick < dmask) {
    vec3 c = mix(dc * L * 1.25, haze, far * 0.4);
    if (bloom * leaf > 0.3 && pick < dmask * 0.6) { ramp = 1; return vec4(vec3(0.95, 0.95, 0.9) * L * 1.15, 0.4 * fade); }
    if (leaf < 0.3) { ramp = 0; return vec4(mix(c * 1.1, vec3(0.85, 0.88, 0.94) * L, SNOW * 0.5), 0.5 * fade); }
    ramp = 2;
    return vec4(c, 0.66 * fade);
  }
  ramp = 2;
  vec3 c = max(back * (1.3 + 0.4 * gust) + 0.004, back + vec3(0.02, 0.045, 0.025) * (1.0 - 0.75 * NIGHT));
  if (SNOW > 0.1 && fract(h * 7.3) < SNOW * 0.6) c = mix(c, vec3(0.88, 0.91, 0.96) * L, 0.6);
  return vec4(c, (far > 0.5 ? 0.66 : 0.62 + 0.3 * h) * fade);
}

float pine(vec2 q, float cx, float tip, float wid, float ph, float t, out float tier) {
  float k = (q.y - tip) / (1.05 - tip);
  tier = 0.0;
  if (k < 0.0) return 0.0;
  float sway = ((0.005 + 0.01 * GUST) * sin(t * 0.8 + ph) + 0.003 * GUST * sin(t * 1.9 + ph * 2.0)) * (1.0 - k) * (1.0 - k);
  float x = q.x - cx - sway;
  tier = fract(k * 7.0 + ph);
  float w = wid * (0.05 + k) * (0.5 + 0.5 * tier) * (0.85 + 0.3 * noise(vec2(k * 40.0, ph * 9.0)));
  return abs(x) < max(w, 0.006 * step(0.6, k)) ? 1.0 : 0.0;
}

float crown(vec2 q, vec2 c, float r, float ph, float t, out vec2 d) {
  float sway = (0.003 + 0.004 * GUST) * sin(t * 1.1 + ph);
  d = (q - c - vec2(sway, 0.0)) / vec2(r * 1.3, r);
  return length(d) + 0.4 * (noise(d * 3.0 + ph * 7.0 + vec2(t * 0.12, 0.0)) - 0.5);
}

// 0 sky, 1 Tunnel View slope, 2 valley forest, 3 El Capitan, 4 Lower Cathedral, 5 the wall right of the fall,
// 6 Middle Cathedral, 7 Sentinel ridge, 8 Half Dome and Clouds Rest. Front to back, so most cells stop early.
int classify(vec2 q, out float top) {
  top = hillTop(q.x);
  if (q.y > top) return 1;
  top = floorTop(q.x);
  if (q.y > top) return 2;
  if (q.x < -0.13) { top = elTop(q.x); if (q.x < elEdge(q.y) && q.y > top) return 3; }
  top = lbTop(q.x);
  if (q.y > top) return 4;
  top = rbTop(q.x);
  if (q.y > top) return 5;
  top = mcTop(q.x);
  if (q.y > top) return 6;
  if (q.x < 0.45) { top = sentTop(q.x); if (q.y > top) return 7; }
  if (q.x < 0.25) { top = hdTop(q.x); if (q.y > top) return 8; }
  top = 0.0;
  return 0;
}

float rim(vec2 q, float depth) {
  return FRONT * smoothstep(-0.05, 0.02, ALT) * exp(-dot(q - SUNP, q - SUNP) / 0.006) * (1.0 - smoothstep(0.0, 0.02, depth)) * 0.8;
}

vec4 shade(int id, vec2 q, float top, float h, float t, inout int ramp, inout vec3 back) {
  float depth = q.y - top;
  if (id == 1) {
    vec4 g = forest(q, depth, 0.0, clamp((0.95 - q.y) / 0.55, 0.0, 1.0) * 0.45, h, ramp, back);
    float band = exp(-pow((depth - 0.05) / 0.007, 2.0)) * smoothstep(-0.66, -0.6, q.x) * (1.0 - smoothstep(-0.26, -0.18, q.x));
    back = mix(back, vec3(0.5, 0.49, 0.47) * lightAt(nrm(215.0, 1.0), 0.3, 0.0), band * 0.4);
    return g;
  }
  if (id == 2) return forest(q, depth, 1.0 - smoothstep(0.71, 0.86, q.y), 0.0, h, ramp, back);
  if (id == 3) {
    float ex = elEdge(q.y);
    float but = smoothstep(0.42, 0.45, q.y) * smoothstep(-0.32, -0.3, q.x);
    float az = mix(275.0, 250.0, smoothstep(-0.75, -0.5, q.x));
    az = mix(az, 228.0, max(but, 1.0 - smoothstep(0.0, 0.03, ex - q.x)));
    vec4 g = rock(q, depth, clamp((0.73 - q.y) / 0.5, 0.0, 1.0), nrm(az, 0.2), 0.03, 1.0, 0.0, 0.08 * but, 0.0, h, ramp, back);
    back *= mix(0.8, 1.08, smoothstep(-0.75, -0.33, q.x)) * (1.0 + 0.1 * but)
      * (1.0 - 0.15 * exp(-pow((q.x + 0.35) / 0.025, 2.0) - pow((q.y - 0.4) / 0.04, 2.0)));
    back += SUNC * rim(q, depth);
    return g;
  }
  if (id == 4) {
    vec4 g = rock(q, depth, clamp((0.78 - q.y) / 0.28, 0.0, 1.0) * 0.92, nrm(285.0, 0.2), 0.06, 1.2, 31.0, 0.3, 0.0, h, ramp, back);
    float wood = (1.0 - smoothstep(0.016, 0.03, depth + 0.012 * noise(q * 90.0))) * smoothstep(0.19, 0.21, q.x) * (1.0 - smoothstep(0.29, 0.305, q.x));
    vec3 con = mix(vec3(0.085, 0.155, 0.095), vec3(0.05, 0.095, 0.075), WINT);
    back = mix(back, mix(con, vec3(0.8, 0.84, 0.9), SNOW * 0.5) * lightAt(nrm(270.0, 2.0), 0.9, 0.0), wood * 0.85);
    if (wood > 0.5) { ramp = 2; g = vec4(back * 1.4 + 0.01, 0.6); }
    back *= 1.0 - 0.5 * exp(-pow((q.x - FX) / 0.018, 2.0)) * smoothstep(LIP - 0.04, LIP, q.y);
    return g;
  }
  if (id == 5) {
    vec4 g = rock(q, depth, clamp((0.78 - q.y) / 0.37, 0.0, 1.0) * 0.85, nrm(300.0, 0.12), 0.07, 1.1, 47.0, 0.2, 0.0, h, ramp, back);
    back *= 1.0 - 0.5 * exp(-pow((q.x - FX) / 0.02, 2.0)) * smoothstep(LIP - 0.04, LIP, q.y);
    return g;
  }
  if (id == 6) {
    vec4 g = rock(q, depth, clamp((0.76 - q.y) / 0.39, 0.0, 1.0) * 0.95, nrm(290.0, 0.25), 0.12, 1.2, 83.0, 0.15 + 0.3 * smoothstep(0.5, 0.6, q.x), 0.0, h, ramp, back);
    back *= 1.0 - 0.55 * exp(-pow((q.x - FX - 0.004) / 0.016, 2.0)) * smoothstep(LIP - 0.03, LIP + 0.01, q.y);
    back += SUNC * rim(q, depth);
    return g;
  }
  if (id == 7) {
    if (q.x - 0.8 * (q.y - 0.52) + 0.07 * (noise(q * 18.0) - 0.5) + 0.03 * (noise(q * 70.0) - 0.5) < 0.03) return forest(q, depth, 0.85, clamp((0.7 - q.y) / 0.23, 0.0, 1.0) * 0.6, h, ramp, back);
    float face = smoothstep(0.03, 0.08, q.x);
    vec4 g = rock(q, depth, clamp((0.7 - q.y) / 0.23, 0.0, 1.0) * 0.9, normalize(mix(nrm(250.0, 0.5), nrm(325.0, 0.15), face)), 0.17, 1.4, 57.0, mix(0.85, 0.15, face), HSNOW * smoothstep(0.18, 0.23, q.x), h, ramp, back);
    back += SUNC * rim(q, depth);
    return g;
  }
  if (id == 8) {
    float u = (q.x - HDX) / HDM;
    float dome = step(q.y, cloudsRest(q.x)) * smoothstep(-0.05, -0.035, u) * (1.0 - smoothstep(0.12, 0.14, u));
    float face = dome * (1.0 - smoothstep(-0.003, 0.003, u + 0.004 - 0.25 * (q.y - HDY) / HDM));
    vec3 n = normalize(mix(mix(nrm(250.0, 0.7), nrm(mix(248.0, 195.0, smoothstep(0.0, 0.1, u)), 0.6), dome), nrm(285.0, 0.08), face));
    float elev = max(clamp((0.75 - q.y) / 0.3, 0.55, 1.0), 0.95 * dome);
    vec4 g = rock(q, depth, elev, n, mix(0.42, 0.16, dome), 1.7, 101.0, 0.0, HSNOW * (1.0 - dome) * 0.75 * (1.0 - smoothstep(0.03, 0.08, depth)), h, ramp, back);
    back *= mix(1.0, 0.75, smoothstep(0.05, 0.12, depth)) * mix(1.0, 1.12, face);
    back += SUNC * rim(q, depth);
    return g;
  }
  back = skyCol(q);
  if (uFine > 1.5) return vec4(0.0);
  float sv = 1.0 - smoothstep(-0.2, -0.11, ALT);
  if (FRONT > 0.5 && ALT > -0.02 && wxClear() > 0.5 && length(q - SUNP) < 0.013) {
    ramp = 1;
    return vec4(1.0, 0.97, 0.9, length(q - SUNP) < 0.007 ? 0.9 : 0.6);
  }
  vec4 bolt = vec4(0.0);
  if (wxBolt(bolt, ramp)) return bolt;
  if (sv > 0.0 && h > 0.982 + 0.018 * min(2.0 * wxG, 1.0)) {
    float tw = 0.75 + 0.25 * sin(t * (0.5 + fract(h * 91.0) * 1.5) + h * 300.0);
    float gs = smoothstep(0.05, 0.29, (HZ - q.y) / K);
    ramp = 1;
    return vec4(mix(vec3(1.0, 0.9, 0.78), vec3(0.8, 0.88, 1.0), fract(h * 37.0)), (0.3 + 0.7 * fract(h * 53.0)) * tw * sv * (0.5 + 0.5 * gs));
  }
  return vec4(0.0);
}

vec4 view(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  setup(t);
  vec2 uv = (cell + 0.5 + gSub) / grid;
  float aspect = grid.x / grid.y * CA;
  float sc = pow(1.6 / aspect, 0.3);
  float hw = 0.5 * aspect * sc;
  vec2 q = vec2((uv.x - 0.5) * aspect * sc, uv.y);
  PX = 1.0 / grid.y;
  float h = hash21(cell);
  float top;
  int layer = classify(q, top);
  vec4 g = shade(layer, q, top, h, t, ramp, back);
  if (layer == 0 && FRONT > 0.5 && ALT > -0.02 && wxClear() > 0.5) {
    float d = length(q - SUNP);
    if (d < 0.013) back = mix(back, mix(SUNC / max(SUNC.r, 0.01), vec3(1.0, 0.97, 0.9), smoothstep(0.08, 0.4, ALT)), 0.6);
  }

  float foot = floorTop(FX);
  float fy = (q.y - LIP) / (foot - LIP);
  if (fy > -0.02 && q.y < foot + 0.06 && abs(q.x - FX) < 0.09) {
    vec3 white = mix(vec3(0.9, 0.93, 0.97), vec3(0.72, 0.86, 0.98), ICE) * lightAt(nrm(290.0, 0.3), 0.5, 0.0) * 1.15;
    if (layer >= 4 && layer <= 6 && fy < 1.0) {
      float sway = ((0.003 + 0.006 * GUST) * sin(t * 0.7 + q.y * 25.0) + 0.006) * fy * (1.0 - 0.8 * ICE);
      float wv = mix(0.003, 0.012, FLOW) * (0.55 + 0.9 * fy) + 0.003 * ICE;
      float dx = q.x - FX - sway;
      float body = 1.0 - smoothstep(wv * 0.45, wv, abs(dx));
      float streak = noise(vec2(dx * 420.0, q.y * 28.0 - t * mix(3.2, 0.12, ICE)));
      float amt = body * (0.3 + 0.7 * streak) * mix(0.45, 1.0, FLOW);
      back = mix(back, white, amt * 0.85);
      if (amt > 0.22) { ramp = 0; g = vec4(white * 1.15, ICE > 0.5 ? 0.7 : 0.45 + 0.5 * streak); }
    }
    vec2 mq = (q - vec2(FX - 0.006, foot - 0.006)) / vec2(0.028 + 0.03 * FLOW, 0.018 + 0.02 * FLOW);
    float churn = noise(vec2(q.x * 45.0 - t * 0.25, q.y * 35.0 + t * 0.9));
    float mist = exp(-dot(mq, mq) * 1.6) * (0.35 + 0.65 * churn) * mix(0.25, 1.0, FLOW) * (1.0 - 0.8 * ICE);
    back = mix(back, white * 0.95, mist * 0.6);
    if (mist > 0.2 && h < 0.5) { ramp = 3; g = vec4(white * 1.1, churn > 0.6 ? 0.5 : 0.2); }
    vec2 cq = (q - vec2(FX + 0.004, foot)) / vec2(0.022, 0.03);
    float cone = ICE * (1.0 - smoothstep(0.6, 1.0, length(cq) + 0.25 * (noise(q * 160.0) - 0.5))) * step(q.y, foot + 0.002);
    if (cone > 0.05) {
      back = mix(back, white, cone * 0.75);
      if (cone > 0.5 && h < 0.5) { ramp = 0; g = vec4(white * 1.2, 0.3); }
    }
  }

  float mo = floor(uOpts.z * 2.0 + 0.5);
  float spring = 1.0 - smoothstep(0.8, 2.0, min(mdist(MONTH, 4.0), mdist(MONTH, 10.0)));
  float morning = smoothstep(5.0, 6.5, uHour) * (1.0 - smoothstep(8.5, 10.5, uHour)) * (0.45 + 0.55 * spring);
  float vm = mo > 1.5 ? 1.0 : mo > 0.5 ? 0.0 : uWeather.x >= 0.0 ? uWeather.y : morning;
  if (vm > 0.0 && layer >= 2 && q.x > -0.14) {
    float band = exp(-pow((q.y - floorTop(q.x) - 0.012) / 0.035, 2.0)) * vm;
    float m = band * smoothstep(0.35, 0.7, fbm(vec2(q.x * 7.0 - t * 0.02, q.y * 22.0)));
    back = mix(back, AMB * 1.5 + SUNC * 0.45 * smoothstep(0.0, 0.1, ALT), m * 0.6);
    g.a *= 1.0 - m;
  }

  if (layer == 3 && uOpts.w < 0.5 && ALT < -0.14) {
    float hr = uHour;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      float ly = 0.3 + 0.05 * fi + 0.03 * hash11(fi * 3.1 + 2.0);
      float lx = elEdge(ly) - 0.02 - 0.25 * hash11(fi * 7.3 + 1.0);
      vec2 lc = floor(vec2((lx / (aspect * sc) + 0.5) * grid.x, ly * grid.y));
      float on = (step(18.5, hr) * step(hr, 21.0 + 2.5 * hash11(fi + 4.0)) + step(3.8 + hash11(fi + 6.0), hr) * step(hr, 6.5))
        * step(WINT * 0.8, hash11(fi + 11.0));
      if (lc == cell && on > 0.5) {
        ramp = 1;
        back += vec3(0.06, 0.045, 0.02);
        return vec4(1.0, 0.86, 0.6, 0.35 + 0.1 * sin(t * 0.9 + fi * 2.0));
      }
    }
  }

  float low = mix(1.0, 0.75, smoothstep(0.82, 1.0, q.y));
  back *= low;
  g.rgb *= low;
  if (q.y > 0.6) {
    float tier;
    vec3 fl = lightAt(nrm(250.0, 1.0), 0.25, 0.0);
    float hit = pine(q, -hw + 0.06, 0.64, 0.11, 1.3, t, tier);
    if (hit < 0.5) hit = pine(q, hw - 0.07, 0.72, 0.1, 2.7, t, tier);
    if (hit < 0.5) hit = pine(q, -hw + 0.2, 0.8, 0.08, 4.1, t, tier);
    if (hit < 0.5) hit = pine(q, 0.16, 0.88, 0.05, 5.9, t, tier);
    if (hit > 0.5) {
      back = mix(vec3(0.05, 0.1, 0.06), vec3(0.03, 0.065, 0.05), WINT) * fl * (0.65 + 0.45 * tier);
      back = mix(back, vec3(0.6, 0.63, 0.7) * fl, SNOW * 0.45 * smoothstep(0.6, 1.0, tier));
      ramp = 2;
      vec3 c = back * (tier > 0.7 ? 1.8 : 1.35) + 0.006;
      if (SNOW > 0.2 && tier > 0.8 && h < SNOW * 0.35) c = vec3(0.85, 0.88, 0.94) * fl;
      return vec4(c, h < 0.6 ? 0.85 : 0.7);
    }
    float leaf, bloom;
    for (int i = 0; i < 2; i++) {
      bool dog = i == 1;
      vec2 c = dog ? vec2(-hw + 0.37, 0.93) : vec2(hw - 0.25, 0.9);
      float r = dog ? 0.05 : 0.075;
      vec2 d;
      float f = crown(q, c, r, dog ? 8.1 : 3.3, t, d);
      bool trunk = abs(q.x - c.x - 0.15 * r * sin(q.y * 40.0)) < 0.005 && q.y > c.y;
      if (f < 1.0 || trunk) {
        vec3 lc = leafCol(MONTH + (dog ? 0.25 : -0.1), leaf, bloom);
        if (dog) lc = mix(lc, vec3(0.75, 0.2, 0.12), smoothstep(9.0, 9.8, mod(MONTH, 12.0)) * leaf);
        float dens = f < 1.0 ? leaf : 0.0;
        float shade = clamp(0.55 - 0.45 * d.y - 0.2 * d.x, 0.15, 1.0);
        back = mix(trunk ? vec3(0.07, 0.055, 0.045) * fl : back, lc * fl * (0.3 + 0.45 * shade), dens * 0.8);
        if (dog && bloom * leaf > 0.3 && h > 0.4) { ramp = 1; return vec4(vec3(0.97, 0.96, 0.92) * fl * 1.3, 0.5 + 0.3 * h); }
        if (dens > 0.3) { if (h < 0.4) return vec4(0.0); ramp = 3; return vec4(lc * fl * (0.45 + 0.6 * shade), h < 0.8 ? 0.78 : 0.92); }
        if (trunk || h > 0.6) { ramp = 0; return vec4(mix(vec3(0.24, 0.2, 0.17), vec3(0.85, 0.88, 0.94), SNOW * 0.6) * fl, trunk ? 0.7 : 0.5); }
        return g;
      }
    }
  }
  return g;
}
`,
})
