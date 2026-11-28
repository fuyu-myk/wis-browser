import type { SceneSource } from '@/features/scenes/lib/renderer'
import { withWeather } from '@/features/scenes/lib/weather'

/**
 * Singapore's skyline across Marina Bay from the east, at the place's own time: the sun sets behind the city, the
 * Flyer turns, rooms light by the hour, and the light show runs at 8 and 9 pm.
 * Options: clouds (Auto, Few, Some, Many) and the light show (on, off).
 */
export const MARINA_BAY: SceneSource = withWeather({
  fine: 3,
  ramps: [' .:+*', ' .:=#', ' .-~=', ' -/|\\o()'],
  glsl: `
const float WATER = 0.73;
const float CELL_ASPECT = 7.0 / 12.0;
const float RPU = 0.6;              // view angle per screen height, radians
const float FACING = 4.6251;
const float PI = 3.1415927;
const float TAU = 6.2831853;
const float S = 1.15;               // landmarks are drawn in screen units divided by S
const float FLY_R = 0.093;
const float FLY_HUB = 0.128;
const float FLY_SPIN = TAU / 180.0; // one turn every 3 minutes

float gAspect, gW, gCW, gCH, gT, gDay, gTwi, gRel, gFace, gLamp, gCloud, gShow, gHotel, gOffice, gSunUp, gGlint, gTop;
float gFlyRim, gFlyCap, gCalm;
float gEW, gEH, gLine;
vec2 gSun;
vec3 gSunCol, gUpper, gLow, gAmb, gGlow;
vec4 gInk;
int gRamp;
bool gRefl;

float wrapPi(float a) { return a - TAU * floor((a + PI) / TAU); }
float gap24(float h, float c) { float d = abs(h - c); return min(d, 24.0 - d); }
float pick(float i, float n) { return (i + 0.5) / n; }
void ink(float cov, vec4 g, int r) { if (!gRefl && cov > 0.5) { gInk = g; gRamp = r; } }
float boxCov(float dx, float hw, float h, float top) {
  return clamp((hw - abs(dx)) / gEW + 0.5, 0.0, 1.0) * clamp((top - h) / gEH + 0.5, 0.0, 1.0);
}
float segDist(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a, ba = b - a;
  return length(pa - ba * clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0));
}
float stroke(float a) { return pick(mod(floor(a / (PI / 4.0) + 0.5), 4.0) + 1.0, 8.0); }

void setup(vec2 grid, float t) {
  gAspect = grid.x / grid.y * CELL_ASPECT;
  gW = gAspect / S;
  gCH = 1.0 / grid.y;
  gCW = gAspect / grid.x;
  gEW = gCW / uFine;
  gEH = gCH / uFine;
  gLine = uFine > 1.5 ? 0.55 : 1.0;
  gT = t;
  float s = uSun.x;
  gDay = daylight();
  gRel = wrapPi(uSun.y - FACING);
  gSun = vec2(0.5 * gAspect + gRel / RPU, s / RPU);
  gSunUp = smoothstep(-0.02, 0.01, s);
  gTwi = exp(-pow((s + 0.04) / 0.1, 2.0));
  float blue = exp(-pow((s + 0.1) / 0.06, 2.0));
  float low = 1.0 - smoothstep(0.05, 0.45, s);
  gFace = max(0.0, -cos(gRel)) * cos(s) * smoothstep(-0.01, 0.05, s) * wxSun();
  gGlint = gFace * low;
  gTop = 0.3 * smoothstep(0.2, 1.0, s);
  gSunCol = mix(vec3(1.0, 0.95, 0.88), vec3(1.0, 0.66, 0.4), low);
  gUpper = mix(vec3(0.025, 0.04, 0.09), vec3(0.18, 0.38, 0.66), gDay) + blue * vec3(0.03, 0.05, 0.14);
  gLow = mix(vec3(0.15, 0.105, 0.13), vec3(0.58, 0.68, 0.78), gDay) + blue * vec3(0.05, 0.04, 0.12);
  gAmb = mix(vec3(0.07, 0.07, 0.1), vec3(0.5, 0.55, 0.62), gDay) + gTwi * vec3(0.1, 0.07, 0.11);
  gLamp = 1.0 - smoothstep(-0.08, 0.1, s);
  float hr = uHour;
  gHotel = 0.07 + 0.62 * exp(-pow(gap24(hr, 21.0) / 3.2, 2.0)) + 0.18 * exp(-pow(gap24(hr, 6.8), 2.0));
  gOffice = 0.06 + 0.46 * smoothstep(6.5, 8.5, hr) * (1.0 - smoothstep(18.0, 22.0, hr)) + 0.14 * exp(-pow(gap24(hr, 20.5) / 2.5, 2.0));
  float cloudAuto = 0.32 + 0.33 * exp(-pow((hr - 15.5) / 2.5, 2.0));
  gCloud = uOpts.x > 0.0 ? uOpts.x : uWeather.x >= 0.0 ? 0.05 + 0.95 * uWeather.x : cloudAuto;
  float show = smoothstep(20.0, 20.02, hr) * (1.0 - smoothstep(20.23, 20.25, hr))
    + smoothstep(21.0, 21.02, hr) * (1.0 - smoothstep(21.23, 21.25, hr));
  gShow = uOpts.y > 0.5 ? 0.0 : show;
  gFlyRim = gLamp * (0.35 + 0.65 * max(smoothstep(16.5, 17.5, hr), 1.0 - smoothstep(0.75, 1.25, hr)));
  gFlyCap = gLamp * (0.15 + 0.85 * smoothstep(8.0, 8.5, hr) * (1.0 - smoothstep(22.25, 22.75, hr)));
  gCalm = 0.0;
  gInk = vec4(0.0);
  gRamp = 0;
  gRefl = false;
  gGlow = vec3(0.0);
}

/* ---------- sky ---------- */

vec3 skyAt(float x, float h) {
  float s = uSun.x;
  float e = max(h, 0.0) * RPU;
  float da = wrapPi((x - 0.5 * gAspect) * RPU - gRel);
  float g = acos(clamp(sin(e) * sin(s) + cos(e) * cos(s) * cos(da), -1.0, 1.0));
  float fwd = 0.5 + 0.5 * cos(da);
  float near = exp(-da * da / 0.14);
  vec3 low = mix(gLow, mix(vec3(0.4, 0.3, 0.45), vec3(0.98, 0.5, 0.24), near), gTwi * 0.85);
  vec3 c = mix(low, gUpper, pow(smoothstep(0.0, 0.45, e), 0.7));
  float band = exp(-e / (0.035 + 0.08 * near));
  vec3 hot = mix(vec3(0.95, 0.25, 0.12), vec3(1.0, 0.6, 0.2), smoothstep(-0.08, 0.04, s));
  c += gTwi * near * band * hot * (0.3 + 0.6 * smoothstep(-0.1, 0.0, s));
  c += gTwi * fwd * max(exp(-e / 0.28) - band, 0.0) * vec3(0.6, 0.26, 0.4) * 0.3;
  c += gTwi * (1.0 - fwd) * exp(-pow((e - 0.1) / 0.06, 2.0)) * vec3(0.3, 0.15, 0.22);
  float lift = smoothstep(-0.14, 0.0, s) * (1.0 - 0.7 * smoothstep(0.1, 0.6, s)) * wxClear();
  float gold = exp(-s * s / 0.05) * gSunUp;
  c += gold * exp(-da * da / 0.3) * exp(-e / 0.35) * vec3(0.4, 0.2, -0.04);
  c = wxSky(c, vec2(x, h));
  vec3 glare = mix(gSunCol, vec3(1.0, 0.78, 0.48), gold);
  c = mix(c, glare, exp(-g * g / 0.04) * 0.4 * lift) + exp(-g * g / 0.0015) * 0.3 * glare * lift;
  vec3 disc = mix(vec3(1.0, 0.92, 0.8), vec3(1.0, 0.7, 0.42), 1.0 - smoothstep(0.02, 0.25, s));
  return mix(c, disc, smoothstep(0.017, 0.013, g) * gSunUp * wxClear());
}

vec4 cloudAt(float x, float h, bool cheap) {
  float k = 0.5 / (h + 0.06);
  vec2 q = vec2((x - 0.5 * gAspect) * k * 1.2 + gT * 0.003 + 3.0, k * 3.0);
  float n = cheap ? 0.5 * noise(q) + 0.25 * noise(q * 2.03 + 17.1) + 0.094 : fbm(q);
  float c0 = mix(0.7, 0.42, gCloud);
  float a = smoothstep(c0, c0 + 0.18, n) * smoothstep(0.0, 0.04, h);
  if (a <= 0.0) return vec4(0.0);
  float core = smoothstep(c0 + 0.05, c0 + 0.3, n);
  float s = uSun.x;
  float da = wrapPi((x - 0.5 * gAspect) * RPU - gRel);
  float near = exp(-da * da / 0.2) * (1.0 - 0.5 * smoothstep(0.0, 0.3, h));
  vec3 day = mix(vec3(0.95, 0.96, 0.98), vec3(0.6, 0.64, 0.72), core);
  vec3 night = vec3(0.045, 0.045, 0.06) + vec3(0.11, 0.075, 0.06) * exp(-h * 4.0);
  vec3 c = mix(night, day, gDay);
  vec3 warm = mix(vec3(0.92, 0.42, 0.55), vec3(1.0, 0.64, 0.28), near * smoothstep(-0.1, 0.0, s));
  float lit = (0.75 + 0.6 * near) * smoothstep(-0.16, -0.06, s - 0.04 * h);
  c = mix(c, warm * lit * (1.0 - 0.45 * core) + vec3(0.06, 0.05, 0.1) * (1.0 - lit), gTwi * 0.9);
  return vec4(wxCloud(c), a * 0.9);
}

vec3 beams(float x, float h, float ox, bool glyph) {
  if (gShow <= 0.0) return vec3(0.0);
  vec2 d = vec2(x - ox, h - 0.243 * S);
  if (d.y < 0.0) return vec3(0.0);
  vec3 acc = vec3(0.0);
  for (int i = 0; i < 5; i++) {
    float fi = float(i);
    float ang = (fi - 2.0) * 0.3 + 0.25 * sin(gT * 0.13 + fi * 1.7);
    vec2 dir = vec2(sin(ang), cos(ang));
    float along = dot(d, dir);
    float across = abs(d.x * dir.y - d.y * dir.x);
    float b = exp(-pow(across / (0.0015 + 0.004 * along), 2.0)) * exp(-along * 1.6) * step(0.0, along);
    vec3 hue = mix(vec3(0.3, 1.0, 0.6), 0.5 + 0.5 * cos(TAU * (fract(gT * 0.015 + fi * 0.13) + vec3(0.0, 0.33, 0.67))), 0.6);
    acc += b * hue;
    float fade = exp(-along * 2.2) * gShow;
    if (glyph && along > 0.0 && fade > 0.12 && across < 0.4 * (abs(dir.y) * gCW + abs(dir.x) * gCH)) {
      gInk = vec4(hue * (0.4 + 0.6 * fade), stroke(atan(dir.y, dir.x)));
      gRamp = 3;
    }
  }
  return acc * gShow * 0.35;
}

/* ---------- buildings (in structure units: screen units divided by S) ---------- */

// Share of three rooms lit in a facade cell. Each room is on with chance p (scaled per room) and keeps its
// state for 5 to 16 minutes; the epochs wrap with the day, so nothing jumps at midnight.
float litRooms(vec2 cell, float id, float p) {
  float lit = 0.0;
  for (int k = 0; k < 3; k++) {
    vec2 r = vec2(cell.x + id * 37.0, cell.y * 3.0 + float(k));
    float h = hash21(r);
    float n = floor(90.0 + 200.0 * h);
    float ep = mod(floor(uHour / 24.0 * n + h * 13.0), n);
    lit += step(hash21(r + vec2(ep * 1.37, ep * 0.71)), p * (0.5 + hash21(r + 19.0)));
  }
  return lit / 3.0;
}

vec3 facade(vec3 alb, float xn, float hn, float glass) {
  float side = 1.0 + 0.12 * xn * sign(gRel) * gDay;
  vec3 c = alb * (gAmb + gTop + gFace * gSunCol * 0.6) * side;
  return c + glass * (gUpper * 0.2 * hn + gFace * gSunCol * 0.1);
}

// Lights a facade cell: p is the chance a room is lit, warm the share of warm bulbs.
vec3 lights(vec2 cell, float id, float p, float warm, vec3 c, float cov) {
  vec3 bulb = mix(vec3(0.82, 0.9, 1.0), vec3(1.0, 0.76, 0.44), warm);
  if (gRefl) {
    gGlow = gGlow * (1.0 - cov) + bulb * p * gLamp * 0.6 * cov;
    return c;
  }
  float lit = litRooms(cell, id, p) * gLamp;
  bulb *= 1.0 - gCalm;
  float pane = mix(0.4, 1.0, step(abs(gSub.x), 0.2)) * mix(0.55, 1.0, step(abs(gSub.y), 0.2));
  c += bulb * lit * 0.3 * pane;
  float glint = gGlint * step(0.8, hash21(cell * 0.37 + id));
  c += gSunCol * glint * 0.25 * pane;
  if (gLamp > 0.3) {
    ink(cov, lit > 0.0 ? vec4(bulb * (0.55 + 0.45 * gLamp), pick(floor(lit * 3.0 + 0.5), 5.0)) : vec4(0.0), 1);
  } else if (glint > 0.2) {
    ink(cov, vec4(mix(c, gSunCol, 0.5), pick(2.0, 5.0)), 1);
  } else if (hash21(cell * 1.7 + id) > 0.3) {
    ink(cov, vec4(c * 0.8, pick(1.0, 5.0)), 1);
  } else ink(cov, vec4(0.0), 1);
  return c;
}

float distantTop(float u) {
  return 0.025 + 0.085 * smoothstep(0.3, 0.42, u) * (1.0 - smoothstep(0.64, 0.74, u)) + 0.08 * smoothstep(0.8, 0.9, u);
}

vec3 distant(vec2 cell, float x, float h, vec3 col) {
  if (h > 0.2) return col;
  const float LOT = 0.02;
  float lot = floor(x / LOT);
  float best = 0.0, id = 0.0, top = 1.0;
  for (float i = -1.0; i <= 1.0; i += 1.0) {
    float l = lot + i;
    float hw = LOT * (0.3 + 0.35 * hash11(l * 3.1));
    float c = (l + 0.5 + 0.4 * (hash11(l * 5.7) - 0.5)) * LOT;
    float ht = distantTop(c / gW) * (0.35 + 0.85 * hash11(l * 1.3 + 7.0));
    float cov = boxCov(x - c, hw, h, ht);
    if (cov > best) { best = cov; id = l; top = ht; }
  }
  if (best <= 0.0) return col;
  vec3 c = mix(facade(vec3(0.42, 0.47, 0.53), 0.0, h / top, 0.3), gLow, mix(0.45, 0.2, gLamp));
  c = lights(cell, id + 50.0, gOffice * 0.6, 0.5, c, best);
  return mix(col, c, best);
}

const vec4 TOWERS[18] = vec4[18](
  vec4(0.360, 0.020, 0.085, 0.0), vec4(0.388, 0.011, 0.128, 3.0), vec4(0.412, 0.017, 0.150, 1.0),
  vec4(0.440, 0.014, 0.112, 0.0), vec4(0.462, 0.021, 0.170, 2.0), vec4(0.492, 0.013, 0.196, 3.0),
  vec4(0.515, 0.016, 0.140, 4.0), vec4(0.540, 0.012, 0.165, 0.0), vec4(0.565, 0.020, 0.125, 2.0),
  vec4(0.592, 0.011, 0.150, 5.0), vec4(0.615, 0.018, 0.105, 0.0), vec4(0.645, 0.013, 0.085, 4.0),
  vec4(0.858, 0.016, 0.115, 0.0), vec4(0.885, 0.014, 0.200, 1.0), vec4(0.912, 0.012, 0.140, 0.0),
  vec4(0.938, 0.022, 0.160, 0.0), vec4(0.972, 0.020, 0.178, 2.0), vec4(1.000, 0.016, 0.130, 0.0));

vec3 towerAlbedo(float id) {
  float k = hash11(id * 7.3);
  return k < 0.35 ? vec3(0.3, 0.38, 0.46) : k < 0.55 ? vec3(0.28, 0.36, 0.38) : k < 0.8 ? vec3(0.56, 0.55, 0.52) : vec3(0.2, 0.24, 0.3);
}

vec3 towers(vec2 cell, float x, float h, vec3 col) {
  if (h > 0.235) return col;
  for (int i = 0; i < 18; i++) {
    vec4 T = TOWERS[i];
    float dx = x - T.x * gW;
    if (abs(dx) > T.y + gCW) continue;
    float xn = dx / T.y;
    float hw = T.w == 2.0 && h > T.z * 0.84 ? T.y * 0.62 : T.y;
    float top = T.z;
    if (T.w == 1.0) top -= T.y * 0.6 * (xn + 1.0);
    if (T.w == 5.0) top -= T.y * 0.6 * (1.0 - xn);
    if (T.w == 4.0) top -= T.y * 0.9 * xn * xn;
    float cov = boxCov(dx, hw, h, top);
    float spire = T.w == 3.0 ? boxCov(dx, 0.0016, h, T.z + 0.03) : 0.0;
    if (max(cov, spire) <= 0.0) continue;
    float id = float(i) + 1.0;
    vec3 c = facade(towerAlbedo(id), xn, h / T.z, 1.0);
    float crown = (T.w == 1.0 || T.w == 3.0 || T.w == 5.0) ? smoothstep(top - 0.012, top - 0.004, h) : 0.0;
    c = lights(cell, id, gOffice * (hash21(vec2(id * 13.0, cell.y)) < 0.5 ? 1.5 : 0.5), hash11(id * 3.1), c, cov);
    c += vec3(0.7, 0.82, 1.0) * crown * gLamp * 0.35;
    c += vec3(0.16, 0.13, 0.1) * gLamp * step(0.65, hash11(id * 5.1)) * exp(-3.0 * h / T.z);
    col = mix(col, c, cov);
    if (spire > 0.0) {
      float blink = gLamp * smoothstep(T.z + 0.024, T.z + 0.03, h) * (0.5 + 0.5 * sin(gT * 2.4));
      col = mix(col, facade(vec3(0.6), 0.0, 1.0, 0.0) + vec3(1.0, 0.15, 0.1) * blink, spire);
    }
  }
  return col;
}

vec3 sands(vec2 cell, float x, float h, vec3 col) {
  if (x < -0.13 || x > 0.2 || h > 0.25) return col;
  vec3 alb = vec3(0.74, 0.73, 0.71);
  for (int i = 0; i < 3; i++) {
    float c = (float(i) - 1.0) * 0.064;
    float f = pow(max(1.0 - h / 0.226, 0.0), 2.5);
    float xl = c - 0.021, xr = c + 0.016 + 0.03 * f;
    float cov = clamp(min(x - xl, xr - x) / gEW + 0.5, 0.0, 1.0) * clamp((0.228 - h) / gEH + 0.5, 0.0, 1.0);
    if (cov <= 0.0) continue;
    float g0 = c + 0.001 + 0.004 * f, g1 = c + 0.001 + 0.016 * f;
    float gap = clamp(min(x - g0, g1 - x) / gEW + 0.5, 0.0, 1.0);
    float leg = smoothstep(g0, g1, x);
    vec3 fc = facade(alb, (x - c) / 0.02, h / 0.226, 0.4) * mix(0.82, 1.0 + 0.12 * f, leg);
    fc = lights(cell, 90.0 + float(i), gHotel, 1.0, fc, cov);
    fc *= 1.0 - 0.45 * max(gap, exp(-pow((x - g0) / (0.5 * gCW * gLine), 2.0)));
    col = mix(col, fc, cov);
  }
  if (h > 0.21 && x > -0.1 && x < 0.132) {
    float top = 0.244 - 0.003 * smoothstep(0.07, 0.13, x) - 0.002 * smoothstep(-0.07, -0.098, x);
    float bot = 0.226 + 0.01 * smoothstep(0.06, 0.13, x) + 0.006 * smoothstep(-0.075, -0.098, x);
    float cov = clamp(min(x + 0.098, 0.13 - x) / gEW + 0.5, 0.0, 1.0)
      * clamp((top - h) / gEH + 0.5, 0.0, 1.0) * clamp((h - bot) / gEH + 0.5, 0.0, 1.0);
    if (cov > 0.0) {
      vec3 dc = facade(alb * 0.9, x / 0.1, 1.0, 0.3);
      float edge = exp(-pow((h - bot) / (gCH * gLine), 2.0)) + 0.5 * exp(-pow((top - h) / (gCH * gLine), 2.0));
      vec3 led = vec3(0.75, 0.88, 1.0) * edge * gLamp;
      if (gRefl) gGlow = gGlow * (1.0 - cov) + led * 0.4 * cov;
      else dc += led * 0.35;
      col = mix(col, dc, cov);
      ink(cov, vec4(mix(dc * 1.2, vec3(0.8, 0.9, 1.0), gLamp), pick(1.0, 8.0)), 3);
    }
  }
  float pt = 0.018 + 0.003 * sin(x * 70.0);
  float pc = clamp(min(x + 0.11, 0.105 - x) / gEW + 0.5, 0.0, 1.0) * clamp((pt - h) / gEH + 0.5, 0.0, 1.0);
  if (pc > 0.0) {
    vec3 pcol = facade(alb * 0.8, 0.0, 0.2, 0.2) + vec3(1.0, 0.75, 0.45) * 0.22 * gLamp;
    col = mix(col, pcol, pc);
    ink(pc, vec4(0.0), 0);
  }
  return col;
}

vec3 dome(vec2 cell, float dx, float h, float w, float ht, float skew, float ribs, vec3 col) {
  float xn = dx / w;
  if (abs(xn) > 1.0 || h > ht * 1.3 + 0.01) return col;
  float base = 0.004;
  float prof = sqrt(1.0 - xn * xn) * (1.0 + skew * xn);
  float cov = clamp((base + ht * prof - h) / gEH + 0.5, 0.0, 1.0);
  if (cov <= 0.0) return col;
  float sn = clamp((h - base) / (ht * (1.0 + skew * xn)), 0.0, 0.999);
  float rr = sqrt(1.0 - sn * sn);
  float lon = asin(clamp(xn / rr, -1.0, 1.0));
  float sp = PI / ribs;
  float xk = w * rr * sin(floor(lon / sp + 0.5) * sp);
  float rd = abs(dx - xk);
  float rib = exp(-pow(rd / (0.32 * gCW * gLine), 2.0));
  vec3 glass = mix(mix(gLow, gUpper, 0.4) * 0.62 + vec3(0.0, 0.03, 0.02), vec3(0.1, 0.19, 0.16), gLamp) * (0.8 + 0.25 * sn);
  vec3 steel = facade(vec3(0.95), xn, sn, 0.0) + vec3(0.45, 0.55, 0.6) * gLamp * 0.6;
  vec3 c = mix(glass, steel, rib * 0.6);
  if (gRefl) gGlow = gGlow * (1.0 - cov) + vec3(0.05, 0.09, 0.08) * gLamp * cov;
  float bend = xk / (w * rr + 1e-4);
  ink(cov, rd < 0.5 * gCW ? vec4(steel * 1.05, pick(abs(bend) < 0.3 ? 3.0 : bend < 0.0 ? 6.0 : 7.0, 8.0)) : vec4(0.0), 3);
  return mix(col, c, cov);
}

vec3 flyer(vec2 cell, float x, float h, vec3 col) {
  vec2 q = vec2(x, h - FLY_HUB);
  if (abs(q.x) > FLY_R + 0.04 || q.y > FLY_R + 0.02) return col;
  float tc = clamp(min(q.x + 0.085, 0.062 - q.x) / gEW + 0.5, 0.0, 1.0) * clamp((0.024 - h) / gEH + 0.5, 0.0, 1.0);
  if (tc > 0.0) {
    vec3 tcol = mix(facade(vec3(0.6, 0.65, 0.66), 0.0, 0.3, 0.5), facade(vec3(0.2, 0.32, 0.2), 0.0, 0.5, 0.0), smoothstep(0.016, 0.02, h));
    tcol += vec3(1.0, 0.82, 0.6) * 0.2 * gLamp * smoothstep(0.018, 0.008, h);
    col = mix(col, tcol, tc);
    ink(tc, vec4(0.0), 0);
  }
  float r = length(q);
  float a = atan(q.y, q.x);
  float rot = gT * FLY_SPIN;
  float w = 0.55 * gCW * gLine;
  float rim = max(exp(-pow((r - FLY_R) / w, 2.0)), 0.45 * exp(-pow((r - FLY_R * 0.955) / w, 2.0)));
  float ks = (a - rot) * 8.0 / PI;
  float sd = abs(fract(ks + 0.5) - 0.5) * PI / 8.0 * r;
  float spoke = 0.3 * exp(-pow(sd / (0.35 * gCW * gLine), 2.0)) * step(r, FLY_R) * smoothstep(0.006, 0.03, r);
  float hub = smoothstep(0.008, 0.004, r);
  float l1 = segDist(q, vec2(0.0), vec2(-0.05, 0.024 - FLY_HUB));
  float l2 = segDist(q, vec2(0.0), vec2(0.03, 0.024 - FLY_HUB));
  float legs = exp(-pow(min(l1, l2) / (0.6 * gCW * gLine), 2.0));
  float kc = floor((a - rot) * 28.0 / TAU + 0.5);
  float ac = rot + kc * TAU / 28.0;
  vec2 cq = q - vec2(cos(ac), sin(ac)) * (FLY_R + 0.0075);
  float cap = exp(-dot(cq / vec2(0.006, 0.0045), cq / vec2(0.006, 0.0045)));
  float line = max(max(rim, spoke), max(legs, hub));
  vec3 steel = facade(vec3(0.88, 0.9, 0.92), 0.0, 1.0, 0.0) + 0.12 * gDay;
  vec3 led = mix(vec3(0.55, 0.75, 1.0), vec3(0.75, 0.6, 1.0), 0.5 + 0.5 * sin(gT * 0.05 + a));
  vec3 lc = steel + led * gFlyRim * 0.7 * (rim + 0.3 * spoke);
  vec3 shell = facade(vec3(0.85), 0.0, 1.0, 0.0);
  vec3 cc = shell + vec3(1.0, 0.92, 0.75) * gFlyCap * 0.75;
  if (gRefl) {
    gGlow = gGlow * (1.0 - max(line, cap)) + led * gFlyRim * 0.25 * rim + vec3(1.0, 0.9, 0.7) * gFlyCap * 0.2 * cap;
    return mix(mix(col, steel, line * 0.7), shell, cap * 0.7);
  }
  col = mix(col, lc, line * 0.85);
  col = mix(col, cc, cap * 0.9);
  float halfCell = 0.4 * (abs(cos(a)) * gCW + abs(sin(a)) * gCH);
  if (abs(cq.x) < 0.5 * gCW && abs(cq.y) < 0.5 * gCH) ink(1.0, vec4(cc * 1.2, pick(5.0, 8.0)), 3);
  else if (abs(r - FLY_R) < halfCell) ink(1.0, vec4(lc * 1.15, stroke(a + PI * 0.5)), 3);
  else if (legs > 0.5) ink(1.0, vec4(lc * 1.1, stroke(l1 < l2 ? atan(0.104, 0.05) : atan(0.104, -0.03))), 3);
  return col;
}

vec3 shore(vec2 cell, float x, float h, vec3 col, float domeX) {
  float garden = 1.0 - smoothstep(0.1, 0.18, abs(x - domeX));
  float top = 0.005 + 0.002 * noise(vec2(x * 90.0, 1.0)) + garden * (0.004 + 0.012 * noise(vec2(x * 60.0, 4.0)));
  float cov = clamp((top - h) / gEH + 0.5, 0.0, 1.0);
  if (cov <= 0.0) return col;
  vec3 c = facade(mix(vec3(0.3, 0.32, 0.33), vec3(0.14, 0.24, 0.14), garden), 0.0, 0.2, 0.0) * 0.8;
  float lamp = step(0.82, hash11(floor(x / 0.012))) * exp(-pow((h - 0.004) / gCH, 2.0) - pow((fract(x / 0.012) - 0.5) / 0.25, 2.0)) * gLamp;
  if (gRefl) gGlow = gGlow * (1.0 - cov) + vec3(1.0, 0.75, 0.45) * lamp * 0.8 * cov;
  else c += vec3(1.0, 0.75, 0.45) * lamp * 0.5;
  ink(cov, lamp > 0.3 ? vec4(1.0, 0.82, 0.55, pick(1.0, 5.0)) : vec4(0.0), 0);
  return mix(col, c, cov);
}

vec3 skyline(vec2 cell, float x, float h, vec3 col) {
  float cw = gCW, ch = gCH, ew = gEW, eh = gEH;
  gCW /= S;
  gCH /= S;
  gEW /= S;
  gEH /= S;
  x /= S;
  h /= S;
  float mbs = 0.27 * gW;
  float domeX = max(mbs - 0.25, 0.125);
  col = distant(cell, x, h, col);
  col = towers(cell, x, h, col);
  col = flyer(cell, x - 0.77 * gW, h, col);
  col = sands(cell, x - mbs, h, col);
  col = dome(cell, x - domeX + 0.065, h, 0.06, 0.105, 0.0, 7.0, col);
  col = dome(cell, x - domeX, h, 0.118, 0.074, 0.15, 11.0, col);
  col = shore(cell, x, h, col, domeX);
  gCW = cw;
  gCH = ch;
  gEW = ew;
  gEH = eh;
  return col;
}

/* ---------- water ---------- */

vec4 water(vec2 cell, vec2 uv, float x, float t, inout int ramp, inout vec3 back) {
  float d = (uv.y - WATER) / (1.0 - WATER);
  float z = 1.0 / (0.03 + d);
  float across = (x - 0.5 * gAspect) * z;
  float sw = noise(vec2(across * 1.1 + t * 0.06, z * 5.0 - t * 0.4));
  float sw2 = noise(vec2(across * 3.2 - t * 0.1, z * 14.0 + t * 0.7));
  float row = noise(vec2((cell.y + gSub.y) * 0.9 + t * 0.3, x * 3.0 - t * 0.2));
  float rx = x + ((sw - 0.5) * 0.03 + (sw2 - 0.5) * 0.016) * (0.1 + d) + (row - 0.5) * 0.012 * (0.3 + d);
  float mh = (uv.y - WATER) * 0.9 + (sw2 - 0.5) * 0.01 * (0.2 + d);
  vec3 sky = skyAt(rx, mh);
  vec4 cl = cloudAt(rx, mh, true);
  sky = mix(sky, cl.rgb, cl.a) + beams(rx, mh, 0.27 * gAspect, false);
  gRefl = true;
  vec3 refl = mh < 0.29 ? skyline(cell, rx, mh, sky) : sky;
  gRefl = false;
  float k = mix(0.8, 0.4, smoothstep(0.0, 1.0, d));
  vec3 body = mix(vec3(0.006, 0.012, 0.02), vec3(0.05, 0.1, 0.12), gDay);
  vec3 col = mix(body, refl, k) * (0.82 + 0.36 * sw);
  col += gGlow * k * (0.3 + 1.4 * sw2 * row);
  float path = exp(-pow((x - gSun.x) / (0.012 + 0.08 * d), 2.0)) * smoothstep(-0.05, 0.02, uSun.x) * max(0.0, cos(gRel));
  float glint = path * pow(sw2, 3.0) * 2.0 * (1.0 - smoothstep(0.1, 0.5, uSun.x)) * wxClear();
  col += gSunCol * glint;
  back = col;
  float glow = dot(gGlow, vec3(0.3, 0.5, 0.2));
  float rip = sw2 * (0.75 + 0.5 * row);
  if (rip > 0.62 || glint > 0.15 || (glow > 0.03 && rip > 0.42)) {
    ramp = 2;
    return vec4(col * 1.18 + 0.02 + gSunCol * glint + gGlow * 1.5, 0.15 + 1.2 * (rip - 0.55) + glint + glow * 2.0);
  }
  return vec4(0.0);
}

vec4 view(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  setup(grid, t);
  vec2 uv = (cell + 0.5 + gSub) / grid;
  float x = uv.x * gAspect;
  float h = WATER - uv.y;
  if (h < 0.0) return water(cell, uv, x, t, ramp, back);
  vec3 col = skyAt(x, h);
  vec4 cl = cloudAt(x, h, false);
  col = mix(col, cl.rgb, cl.a) + beams(x, h, 0.27 * gAspect, true);
  gCalm = 0.3 * exp(-pow((uv.x - 0.5) / 0.2, 2.0));
  float star = hash21(cell);
  if (gInk.a == 0.0 && star > 0.996 + 0.004 * min(2.0 * wxG, 1.0) && h > 0.2 && cl.a < 0.3 && gDay < 0.15) {
    gInk = vec4(vec3(0.85, 0.88, 1.0) * (1.0 - gDay * 6.0), pick(star > 0.9993 ? 3.0 : 1.0, 5.0));
  }
  if (gInk.a == 0.0) wxBolt(gInk, gRamp);
  if (h < 0.29) col = skyline(cell, x, h, col);
  back = col;
  ramp = gRamp;
  return gInk;
}
`,
})
