import type { SceneSource } from '@/features/scenes/lib/renderer'
import { withWeather } from '@/features/scenes/lib/weather'

/**
 * The Golden Gate from Battery Spencer at the place's own time: summer fog rolls in off the Pacific on some days,
 * the hills turn gold in summer, and after dark the towers are floodlit and cars cross with their lights on.
 * Options: fog (Auto, None, Light, Thick).
 */
export const GOLDEN_GATE: SceneSource = withWeather({
  fine: 3,
  ramps: [' .·+*', ' .-~=', ' .:|/\\-_=#+*', " .,':;|!*"],
  glsl: `
const float PI = 3.14159265;
const float CA = 7.0 / 12.0;
const float FACING = 2.4435;
const float HZ = 0.56;
const float ZS = 4.6;      // depth of the south tower; the north tower is at 1
const float YD = -0.27;    // roadway
const float YT = 0.42;     // tower tops
const float YW = -0.56;    // water
const float WL = 0.1;      // half the cable spacing
const float TD = 0.034;    // truss depth
const float HT = 0.678;    // cable rise above the roadway at the towers
const float FAR = 0.021;   // far shoreline row
const float HEAD = 0.095;  // headland shoreline row
const float NX = 0.21;     // north tower, fraction across
const float SX = 0.85;     // south tower
const vec3 IO = vec3(0.8, 0.21, 0.11);
const float NS = 12.0;     // structure ramp length
const float NL = 9.0;      // land ramp length

float gFn, gFd, gAA;
float gAsp, gRow, gCol, gDay, gBlue, gLit, gFog, gT, gFront, gSide, gBack, gSunVis, gDry;
vec2 gN, gD, gPerp, gSunQ;
vec3 gAmb, gSunC, gFogC, gHaze;

float wrapPi(float a) { return mod(a + PI, 2.0 * PI) - PI; }
float bump(float x, float c, float w) { float d = (x - c) / w; return exp(-d * d); }
float span(float a0, float a1, float b0, float b1) { return max(0.0, min(a1, b1) - max(a0, b0)); }
float cover(float d) { return clamp(d / (gRow * gAA) + 0.5, 0.0, 1.0); }
vec4 sg(vec3 c, float i) { return vec4(c, (i + 0.5) / NS); }
vec4 lg(vec3 c, float i) { return vec4(c, (i + 0.5) / NL); }

vec3 body0() { return mix(vec3(0.008, 0.014, 0.028), vec3(0.06, 0.16, 0.23), gDay); }

// Bridge lines: lat -1 far edge, 0 axis, +1 near edge; s is 0 at the north tower and 1 at the south tower.
float sAt(float qx, float lat) {
  vec2 a = gN + gPerp * (lat * WL);
  float den = gD.x - qx * gD.y;
  return den > 0.05 ? (qx * a.y - a.x) / den : -9.0;
}
float xAt(float s, float lat) { return gN.x + gPerp.x * lat * WL + gD.x * s; }
float zAt(float s, float lat) { return gN.y + gPerp.y * lat * WL + gD.y * s; }
float cableH(float s) {
  if (s < 0.0) return HT * pow(max(0.0, 1.0 + s / 0.27), 1.6);
  if (s > 1.0) return HT * pow(max(0.0, 1.0 - (s - 1.0) / 0.27), 1.6);
  float c = 2.0 * s - 1.0;
  return 0.01 + (HT - 0.01) * c * c;
}

vec3 skyAt(vec2 q) {
  float el = -q.y;
  float alt = uSun.x;
  float h = pow(clamp(el / HZ, 0.0, 1.0), 0.55);
  float wb = smoothstep(-0.25, -0.1, alt), wc = smoothstep(-0.11, -0.01, alt), wd = smoothstep(0.0, 0.2, alt);
  vec3 c = mix(vec3(0.025, 0.035, 0.07), vec3(0.006, 0.01, 0.03), h);
  c = mix(c, mix(vec3(0.2, 0.25, 0.45), vec3(0.04, 0.07, 0.2), h), wb);
  c = mix(c, mix(vec3(0.5, 0.48, 0.6), vec3(0.14, 0.2, 0.42), h), wc);
  c = mix(c, mix(vec3(0.47, 0.6, 0.75), vec3(0.13, 0.29, 0.56), h), wd);
  float az = FACING + atan(q.x);
  float dS = wrapPi(uSun.y - az), dA = wrapPi(uSun.y + PI - az);
  float tw = smoothstep(-0.22, -0.03, alt) * (1.0 - smoothstep(0.08, 0.35, alt));
  float near = exp(-dS * dS / 0.7);
  float low = exp(-max(el, 0.0) / (0.1 + 0.25 * near));
  c += (vec3(0.95, 0.42, 0.16) * low + vec3(0.55, 0.42, 0.3) * low * low) * tw * near;
  c += vec3(0.3, 0.17, 0.16) * tw * exp(-max(el, 0.0) / 0.14) * 0.5;
  float anti = exp(-dA * dA / 1.6) * smoothstep(-0.14, -0.01, alt) * (1.0 - smoothstep(0.03, 0.14, alt));
  float sh = max(-alt, 0.0) + 0.012;
  c = mix(c, vec3(0.88, 0.57, 0.62), anti * exp(-pow((el - sh - 0.07) / 0.06, 2.0)) * 0.6);
  c = mix(c, vec3(0.3, 0.33, 0.52), anti * (1.0 - smoothstep(sh - 0.015, sh + 0.015, el)) * 0.5);
  c = wxSky(c, q);
  vec2 d = q - gSunQ;
  float r2 = dot(d, d);
  c += gSunC * gSunVis * wxClear() * (exp(-r2 / 0.0002) * 0.9 + exp(-r2 / 0.015) * 0.2 + exp(-r2 / 0.12) * 0.1);
  float sf = 0.3 + 0.7 * smoothstep(0.02, -0.4, q.x / gAsp);
  float lp = (1.0 - gDay) * sf;
  c += vec3(0.42, 0.2, 0.08) * lp * exp(-max(el, 0.0) / 0.05) + vec3(0.1, 0.06, 0.045) * lp * exp(-max(el, 0.0) / 0.16);
  float l = max(c.r, max(c.g, c.b));
  return l > 0.7 ? c * (0.7 + 0.25 * (1.0 - exp(-(l - 0.7) * 4.0))) / l : c;
}

void setup(vec2 grid, float t) {
  gT = t;
  gAA = 1.0 / uFine;
  gAsp = grid.x / grid.y * CA;
  gRow = 1.0 / grid.y;
  gCol = CA / grid.y;
  gN = vec2((NX - 0.5) * gAsp, 1.0);
  gD = vec2((SX - 0.5) * gAsp * ZS, ZS) - gN;
  vec2 dn = normalize(gD);
  gPerp = vec2(dn.y, -dn.x);
  float alt = uSun.x;
  gDay = daylight();
  gBlue = exp(-pow((alt + 0.075) / 0.06, 2.0));
  gLit = 1.0 - smoothstep(-0.03, 0.06, alt);
  float up = smoothstep(-0.03, 0.02, alt);
  gSunC = mix(vec3(1.0, 0.45, 0.18), vec3(1.0, 0.94, 0.86), smoothstep(0.03, 0.4, alt)) * up * (0.8 + 0.3 * smoothstep(0.0, 0.6, alt)) * wxSun();
  gAmb = mix(vec3(0.02, 0.025, 0.045), vec3(0.45, 0.5, 0.6), gDay) + vec3(0.05, 0.06, 0.12) * gBlue;
  float ca = cos(alt);
  gFront = max(0.0, cos(uSun.y - 6.109)) * ca;
  gSide = max(0.0, cos(uSun.y - 4.538)) * ca;
  float daz = wrapPi(uSun.y - FACING);
  gBack = 0.2 + 0.6 * max(0.0, -cos(daz));
  gSunVis = smoothstep(1.25, 0.95, abs(daz));
  daz = clamp(daz, -1.35, 1.35);
  gSunQ = vec2(tan(daz), -tan(alt) / cos(daz));
  gHaze = skyAt(vec2(0.0, -0.03));
  gDry = smoothstep(0.33, 0.45, uYear) * (1.0 - smoothstep(0.84, 0.95, uYear));
  float day = floor(uYear * 365.0 + 0.5);
  float p = 0.15 + 0.5 * exp(-pow((uYear - 0.55) / 0.16, 2.0));
  float autoF = hash11(day * 1.37 + 0.5) < p ? 0.3 + 0.7 * hash11(day * 7.91 + 3.0) : 0.0;
  autoF *= 1.0 - 0.3 * smoothstep(10.0, 13.0, uHour) * (1.0 - smoothstep(15.0, 18.0, uHour));
  gFog = uOpts.x < 0.125 ? (uWeather.x >= 0.0 ? uWeather.y : autoF) : (uOpts.x - 0.25) / 0.75;
  gFogC = 0.9 * gAmb + mix(gSunC, vec3(dot(gSunC, vec3(0.33))), 0.45) * (0.3 + 0.2 * gBack) + vec3(0.045, 0.045, 0.06) * (1.0 - gDay);
  gFogC += vec3(0.25, 0.14, 0.15) * golden() * smoothstep(0.4, 0.8, gBack);
}

float fogBase() { return mix(YW - 0.03, YD + 0.13, pow(gFog, 1.4)); }

float fogNoise(vec2 q) {
  if (gFog <= 0.0) return 0.5;
  float z = q.y > 0.004 ? min(-fogBase() / q.y, 40.0) : 40.0;
  vec2 p = vec2(q.x * z * 1.8 + gT * 0.02, z * 1.4 - gT * 0.006);
  float n = noise(p) * 0.55 + noise(p * 2.7 + 9.0) * 0.3 + noise(p * 6.1 + 3.0) * 0.15;
  return mix(0.5, n, 0.3 + 0.7 * smoothstep(30.0, 5.0, z));
}

// Fog over a surface at height y and ground point w (x, z): returns its share and fogs c.
float fogged(inout vec3 c, float y, vec2 w) {
  gFd = 0.0;
  if (gFog <= 0.0) return 0.0;
  float z = max(w.y, 0.3);
  float lv = pow(gFog, 1.4);
  float side = clamp(w.x / z / (0.5 * gAsp), -1.0, 1.0);
  float top = fogBase() + (gFn - 0.5) * (0.13 + 0.05 * lv) + 0.05 * side * (0.4 + 0.6 * lv);
  float d = max(top - y, 0.0);
  float f = (1.0 - exp(-d * mix(5.0, 22.0, lv))) * smoothstep(0.0, 0.2, gFog) * mix(0.75, 1.0, lv);
  f *= mix(smoothstep(0.3, 0.62, gFn), 1.0, smoothstep(0.35, 0.8, lv));
  gFd = d;
  vec3 fc = gFogC * (0.58 + 0.4 * smoothstep(0.25, 0.8, gFn));
  fc += gSunC * 0.4 * smoothstep(1.6, 0.6, abs(wrapPi(uSun.y - FACING - atan(w.x / z)))) * (1.0 - gBack) * smoothstep(0.35, 0.0, uSun.x);
  fc += vec3(1.0, 0.55, 0.25) * gLit * 0.1 * exp(-abs(y - YD) * 10.0);
  fc += vec3(0.08, 0.05, 0.025) * (1.0 - gDay) * smoothstep(0.1, -0.6, w.x / z / gAsp);
  c = mix(c, fc, f);
  return f;
}

float farTop(float x, float col, out float city) {
  city = smoothstep(0.48, 0.4, x);
  float hill = 0.012 + 0.014 * bump(x, 0.07, 0.08) + 0.012 * bump(x, 0.32, 0.08)
    + 0.026 * bump(x, 0.6, 0.09) + 0.044 * bump(x, 0.72, 0.065) + 0.005 * noise(vec2(x * 40.0, 1.0));
  float hb = hash11(floor(col / 2.0) * 3.1 + 1.0);
  float bld = city * (0.004 + 0.008 * hb * hb + 0.026 * bump(x, 0.085, 0.035) * hb);
  bld += 0.03 * sqrt(max(0.0, 1.0 - pow(abs(x - 0.068) / 0.0065, 4.0)));
  return FAR - hill - bld;
}

float headTop(float x) {
  float k = smoothstep(0.84, 1.03, x);
  return HEAD - 0.12 * pow(k, 0.85) - 0.01 * noise(vec2(x * 30.0, 4.0)) * k;
}

float tower(float u, float y, float cw, float rh, out float side, out float beam) {
  side = 0.0; beam = 0.0;
  if (y - rh * 0.5 > YT + 0.014 || abs(u) - cw > 0.08) return 0.0;
  float H = YT - YD;
  float f = (y - YD) / H;
  float st = step(0.34, f) + step(0.57, f) + step(0.78, f);
  float hw = 0.074 - 0.012 * clamp(f, 0.0, 1.0);
  float leg = 0.034 - 0.0035 * st;
  float u0 = u - cw * 0.5, u1 = u + cw * 0.5;
  float y0 = y - rh * 0.5, y1 = y + rh * 0.5;
  float vis = span(y0, y1, YW, YT + 0.014) / rh;
  float legs = (span(u0, u1, -hw, -hw + leg) + span(u0, u1, hw - leg, hw)) / cw * vis;
  side = (span(u0, u1, -hw + 0.68 * leg, -hw + leg) + span(u0, u1, hw - 0.32 * leg, hw)) / cw * vis;
  float inner = span(u0, u1, -hw + leg, hw - leg) / cw;
  float b = span(y0, y1, YD - 0.012, YD + 0.03 * H) + span(y0, y1, YD + 0.3 * H, YD + 0.34 * H)
    + span(y0, y1, YD + 0.53 * H, YD + 0.57 * H) + span(y0, y1, YD + 0.74 * H, YD + 0.78 * H)
    + span(y0, y1, YD + 0.94 * H, YT);
  beam = inner * b / rh;
  if (y < YD - 0.012) {
    float v = (YD - y) / (YD - YW);
    float iw = hw - leg;
    float dd = min(abs(u - iw * (1.0 - 2.0 * v)), abs(u + iw * (1.0 - 2.0 * v)));
    beam += clamp((0.007 + 0.5 * cw - dd) / cw, 0.0, 1.0) * inner;
  }
  return clamp(legs + beam, 0.0, 1.0);
}

vec3 towerCol(float side, float beam, float cov, float y) {
  float fc = clamp((y - YD) / (YT - YD), -0.4, 1.0);
  vec3 front = IO * (gAmb * 1.1 + gSunC * (0.3 * gBack + 0.8 * gFront));
  vec3 west = IO * (gAmb * 0.85 + gSunC * gSide * 1.1);
  vec3 c = mix(front, west, clamp(side / max(cov, 1e-3), 0.0, 1.0));
  c *= 1.0 - 0.2 * clamp(beam / max(cov, 1e-3), 0.0, 1.0);
  float f = (y - YD) / (YT - YD);
  float fs = f - (f > 0.78 ? 0.78 : f > 0.57 ? 0.57 : f > 0.34 ? 0.34 : 0.03);
  float fl = 0.38 + 0.3 * (1.0 - fc) * (1.0 - fc) + 0.25 * exp(-max(fs, 0.0) / 0.06);
  c += (IO * vec3(1.0, 1.1, 0.9) + vec3(0.05, 0.025, 0.0)) * gLit * fl * mix(1.0, 0.3, smoothstep(-0.2, 0.0, uSun.x));
  return c;
}

float cars(vec2 q, float lat, float dir, float dens) {
  float s = sAt(q.x, lat);
  if (s < -0.4 || s > 1.28) return 0.0;
  float z = zAt(s, lat);
  float dy = abs(q.y + (YD + 0.004) / z) / gRow;
  if (dy > 0.8) return 0.0;
  float per = abs(sAt(q.x + gCol, lat) - s) * 90.0;
  float u = s * 90.0 - dir * gT * 0.85 + lat * 37.0;
  float v = 0.0;
  if (per < 0.9) {
    float k = floor(u);
    for (int i = -1; i <= 1; i++) {
      float kk = k + float(i);
      float on = step(hash11(kk * 1.31 + lat * 7.0 + 2.0), dens);
      float dx = (kk + 0.2 + 0.6 * hash11(kk * 2.7 + 1.0) - u) / per;
      v += on * exp(-dx * dx * 2.0);
    }
  } else {
    v = dens * (0.55 + 0.45 * noise(vec2(u * 0.5, lat))) * min(1.0, 0.5 + 0.15 * per);
  }
  return min(v, 1.0) * (1.0 - dy / 0.8);
}

float lamps(vec2 q, float lat) {
  float s = sAt(q.x, lat);
  if (s < -0.4 || s > 1.28) return 0.0;
  float z = zAt(s, lat);
  float dy = abs(q.y + (YD + 0.02) / z) / gRow;
  if (dy > 0.8) return 0.0;
  float per = abs(sAt(q.x + gCol, lat) - s) * 56.0;
  float dx = (fract(s * 56.0 + 0.5) - 0.5) / max(per, 1e-4);
  float v = per < 0.8 ? exp(-dx * dx * 3.0) : 0.5 + 0.1 * min(per, 4.0);
  return v * (1.0 - dy / 0.8);
}

float cable(vec2 q, float lat, out float g, out float y, out float bc) {
  g = 0.0; y = 0.0; bc = 0.0;
  float x0 = q.x - 0.5 * gCol, x1 = q.x + 0.5 * gCol;
  float s0 = sAt(x0, lat), s1 = sAt(x1, lat);
  if (s1 < -0.4 || s0 > 1.27) return 0.0;
  float h0 = YD + cableH(s0), h1 = YD + cableH(s1);
  float z0 = zAt(s0, lat), z1 = zAt(s1, lat);
  float y0 = -h0 / z0, y1 = -h1 / z1;
  float c0 = q.y - 0.5 * gRow, c1 = q.y + 0.5 * gRow;
  if (max(y0, y1) < c0 || min(y0, y1) > c1) return 0.0;
  y = 0.5 * (h0 + h1);
  float m = (y1 - y0) / gRow * 12.0 / 7.0;
  float off = (0.5 * (y0 + y1) - q.y) / gRow;
  float w = clamp(3.6 / (0.5 * (z0 + z1)), 1.0, 4.0), sp = 10.0 * gAA;
  bc = clamp((0.5 * (w + sp) - abs(off) * 12.0 / sqrt(1.0 + m * m)) / sp, 0.0, 1.0) * min(1.0, w / sp);
  g = abs(m) < 0.45 ? (off > 0.2 ? 7.0 : 6.0) : abs(m) > 2.6 ? 3.0 : m > 0.0 ? 5.0 : 4.0;
  return clamp(1.0 - abs(off) / (0.6 + 0.5 * abs(m)), 0.25, 1.0);
}

float hangers(vec2 q, float lat, out float dense, out float z, out float bc) {
  dense = 0.0; z = 1.0; bc = 0.0;
  float s = sAt(q.x, lat);
  if (s < -0.3 || s > 1.26) return 0.0;
  float per = abs(sAt(q.x + gCol, lat) - s) * 80.0;
  float sk = floor(s * 80.0 + 0.5) / 80.0;
  if (abs(sk) < 0.006 || abs(sk - 1.0) < 0.006) return 0.0;
  z = zAt(sk, lat);
  float top = -(YD + cableH(sk)) / z;
  if (q.y < top || q.y > -YD / z) return 0.0;
  float dx = (q.x - xAt(sk, lat) / z) / gCol;
  float fade = smoothstep(0.0, 0.8 * gRow, q.y - top);
  float thin = smoothstep(0.35, 1.2, per);
  dense = thin * fade;
  bc = (1.0 - thin) * fade * clamp((0.5 * (0.2 + gAA) - abs(dx)) / gAA, 0.0, 1.0) * min(1.0, 0.2 / gAA);
  return (1.0 - thin) * smoothstep(0.7, 0.25, abs(dx)) * fade;
}

vec4 view(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  setup(grid, t);
  bool fineP = uFine > 1.5;
  vec2 pos = cell + 0.5 + gSub;
  vec2 uv = pos / grid;
  vec2 q = vec2((uv.x - 0.5) * gAsp, uv.y - HZ);
  vec2 qc = vec2(((cell.x + 0.5) / grid.x - 0.5) * gAsp, (cell.y + 0.5) / grid.y - HZ);
  float h = hash21(cell);
  gFn = fogNoise(q);
  vec4 g = vec4(0.0);
  int rp = 0;
  vec3 col = vec3(0.0);
  float city;
  float ft = farTop(uv.x, cell.x, city);
  bool right = uv.x > 0.8;
  float ht = right ? headTop(uv.x) : 1.0;
  float nl = smoothstep(0.9, 0.35, gDay);

  if (q.y < min(ft, ht) + gRow) {
    col = skyAt(q);
    float el = -qc.y;
    float night = 1.0 - gDay;
    if (h > 0.989 + 0.011 * min(2.0 * wxG, 1.0) && el > 0.07 && night > 0.3) {
      rp = 0;
      float tw = 0.3 * sin(t * (0.5 + fract(h * 91.0) * 1.5) + h * 300.0);
      g = vec4(0.85, 0.9, 1.0, (0.3 + tw + (fract(h * 53.0) > 0.85 ? 0.35 : 0.0)) * smoothstep(0.3, 0.8, night) * smoothstep(0.07, 0.2, el));
    }
    float sd = length((qc - gSunQ) / vec2(gCol, gRow) * vec2(1.0, 1.7));
    if (gSunVis > 0.0 && sd < 1.6 && gSunC.r > 0.05 && wxClear() > 0.5) { rp = 0; g = vec4(1.0, 0.95, 0.85, (1.0 - sd / 1.6) * gSunVis * 0.85); }
    wxBolt(g, rp);
  }

  float cl = cover(q.y - ft) * step(q.y, FAR + gRow);
  if (cl > 0.0) {
    vec3 hill = mix(vec3(0.15, 0.22, 0.13), vec3(0.42, 0.36, 0.22), gDry * 0.6);
    float lot = floor(cell.x / 2.0);
    vec3 town = vec3(0.8, 0.78, 0.74) * (0.62 + 0.5 * hash11(lot * 1.9));
    vec3 lc = mix(hill, town, city) * (gAmb + gSunC * gBack) * (0.85 + 0.3 * noise(pos * vec2(0.5, 1.0)) * (1.0 - city));
    lc = mix(lc, gHaze, 0.2 * gDay);
    lc += vec3(0.12, 0.07, 0.035) * nl * (city * (0.55 + 0.45 * hash11(lot * 2.3)) + 0.15);
    vec4 lgl = vec4(0.0);
    float ftc = farTop((cell.x + 0.5) / grid.x, cell.x, city);
    float depth = clamp((qc.y - ftc) / max(FAR - ftc, 1e-3), 0.0, 1.0);
    float dens = mix(0.12, 0.8, city) * smoothstep(0.0, 0.15, depth);
    if (FAR - qc.y < gRow) dens = max(dens, 0.25 + 0.65 * city);
    if (nl > 0.0 && qc.y > ftc && fract(h * 7.3) > 1.0 - dens) {
      float tw = 0.72 + 0.28 * sin(t * (0.4 + 1.8 * fract(h * 37.0)) + h * 50.0);
      tw *= 1.0 - 0.55 * step(0.93, noise(vec2(h * 40.0, t * 0.7)));
      vec3 c = fract(h * 71.0) > 0.62 ? vec3(0.92, 0.95, 1.0) : vec3(1.0, 0.8, 0.46);
      lgl = lg(mix(lc, c * tw, nl), fract(h * 17.0) > 0.9 ? 8.0 : fract(h * 13.0) > 0.5 ? 4.0 : 1.0);
      lc += c * nl * tw * (0.04 + 0.6 * exp(-dot(gSub * vec2(1.0, 1.7), gSub * vec2(1.0, 1.7)) * 12.0));
    } else if (gDay > 0.3 && city > 0.5 && h > 0.55) {
      lgl = lg(vec3(-1.0), h > 0.85 ? 6.0 : 4.0);
    }
    float f = fogged(lc, YW + (FAR - q.y) * 26.0, vec2(q.x * 26.0, 26.0));
    col = mix(col, lc, cl);
    if (lgl.r < 0.0) lgl.rgb = col * 1.12 + 0.01;
    if (cl > 0.5) { g = lgl; rp = 3; g.a *= step(f, 0.5); }
  }

  float sx = floor(0.72 * grid.x);
  if (abs(cell.x - sx) < 0.5 && q.y > ft - 0.045 && q.y < ft + 0.5 * gRow && gFog < 0.9) {
    bool tip = q.y < ft - 0.03;
    float mast = fineP ? step(abs(gSub.x), 0.2) : 1.0;
    col = mix(col, vec3(0.3, 0.28, 0.3) * (gAmb + gSunC * 0.5), 0.5 * mast);
    if (tip) col += vec3(0.4, 0.03, 0.02) * (1.0 - gDay) * mast;
    rp = 2;
    g = sg(tip && gDay < 0.5 ? vec3(1.0, 0.2, 0.12) : mix(col, vec3(0.75, 0.7, 0.7) * (gAmb + gSunC * 0.5), 0.6), tip ? 10.0 : 3.0);
  }

  float cw = cover(q.y - FAR);
  if (cw > 0.0) {
    float qy = max(q.y, 0.004);
    float zw = -YW / qy;
    float X = q.x * zw;
    float near = smoothstep(16.0, 1.5, zw);
    float w1 = noise(vec2(X * 2.5 + t * 0.04, zw * 7.0 - t * 0.45));
    float w2 = noise(vec2(X * 6.0 - t * 0.06, zw * 16.0 - t * 0.7));
    float wave = mix(0.5, w1 * 0.65 + w2 * 0.35, 0.15 + 0.85 * near);
    float wob = (wave - 0.5) * gCol * (2.0 + 4.0 * near);
    float fres = mix(0.85, 0.35, smoothstep(0.0, 0.4, qy));
    bool head = right && q.y > ht;
    float shore = head ? HEAD : FAR;
    float mq = 2.0 * shore - q.y + (wave - 0.5) * gRow * 1.5;
    vec3 sky = skyAt(vec2(q.x + wob, -q.y + (wave - 0.5) * 0.02));
    vec3 land = head ? mix(sky * 0.7, vec3(0.12, 0.16, 0.1) * (gAmb + gSunC * gSide * 0.5), 0.45)
      : mix(gHaze * 0.5, vec3(0.008, 0.012, 0.024), 1.0 - gDay) + vec3(0.1, 0.06, 0.03) * nl * (city + 0.15);
    vec3 refl = mix(sky, land, cover(mq - (head ? ht : ft)));
    vec3 body = body0();
    vec3 wc = mix(body, refl, fres) * (0.85 + 0.3 * wave);
    vec4 wg = vec4(0.0);
    int wr = 1;
    float qb = -YW / ZS;
    float scx = (SX - 0.5) * gAsp;
    float mt = 2.0 * qb - q.y;
    if (abs(q.x - scx) < 0.03 && mt < qb) {
      float sd, sb;
      float rc = tower((q.x + wob - scx) * ZS, -mt * ZS, gCol * gAA * ZS * 1.5, gRow * gAA * ZS, sd, sb);
      wc = mix(wc, towerCol(sd, sb, rc, -mt * ZS) * 0.6 + body * 0.2, rc * 0.75 * (0.6 + 0.4 * wave));
    }
    float lt = (city * 0.9 + 0.1) * nl * step(0.42, hash11(cell.x * 1.7 + 0.3)) * float(!head);
    if (lt > 0.0) {
      float tr = exp(-(q.y - FAR) / 0.07) * (0.25 + 1.3 * max(wave - 0.4, 0.0)) * (0.4 + 0.6 * hash11(cell.x * 3.1));
      wc += vec3(1.0, 0.75, 0.45) * tr * 0.6 * lt * (0.3 + 0.7 * exp(-gSub.x * gSub.x * 14.0));
      if (tr * lt > 0.2 && w2 > 0.5) wg = vec4(vec3(1.0, 0.8, 0.5) * min(1.0, tr * lt * 1.3), 0.3 + 0.5 * tr);
    }
    float qg = -gSunQ.y;
    float glit = gSunVis * gSunC.r * wxClear() * exp(-pow((q.x - gSunQ.x) / (0.012 + 0.16 * qy), 2.0))
      * exp(-pow((q.y - qg) / (0.12 + 0.6 * clamp(qg, 0.0, 0.4)), 2.0)) * exp(-max(qg - 0.45, 0.0) * 6.0);
    wc += gSunC * glit * 0.3 * (0.4 + wave);
    if (!fineP) {
      float sp = noise(vec2(cell.x * 1.7 + cell.y * 3.1, t * 1.2));
      if (glit * sp > 0.45) { wr = 0; wg = vec4(mix(gSunC, vec3(1.0), 0.5), min(1.0, glit * sp * 1.4)); }
      else if (wg.a == 0.0 && wave > 0.6 && near > 0.05) wg = vec4(wc * 1.35 + 0.02, (wave - 0.6) * 2.2 * (0.4 + 0.6 * near) * (0.5 + 0.5 * gDay));
    }
    float f = fogged(wc, YW, vec2(X, zw));
    if (f > 0.4) {
      float crest = smoothstep(0.5, 0.8, gFn) * smoothstep(0.4, 0.8, f);
      wg = crest * h > 0.22 ? vec4(wc * 1.12 + 0.015, 0.2 + 0.45 * crest) : vec4(0.0);
      wr = 1;
    }
    col = mix(col, wc, cw);
    if (cw > 0.5) { g = wg; rp = wr; }
  }

  if (right) {
    float ch = cover(q.y - ht) * cover(HEAD - q.y);
    if (ch > 0.0) {
      vec3 veg = mix(vec3(0.12, 0.2, 0.1), vec3(0.4, 0.33, 0.18), gDry * 0.7);
      veg = mix(veg, vec3(0.38, 0.3, 0.24), smoothstep(HEAD - 0.03, HEAD, q.y) * 0.6);
      vec3 hc = veg * (gAmb + gSunC * (0.3 + 0.7 * gSide)) * (0.8 + 0.3 * fbm(pos * vec2(0.3, 0.5)));
      hc = mix(hc, gHaze, 0.12 * gDay);
      vec4 hg = h > 0.55 ? lg(hc * (h > 0.8 ? 1.3 : 0.7), h > 0.85 ? 5.0 : 2.0) : vec4(0.0);
      if (h < 0.02 && gDay < 0.6) {
        hg = lg(mix(hc, vec3(1.0, 0.8, 0.5), smoothstep(0.6, 0.2, gDay)), 1.0);
        hc += vec3(1.0, 0.8, 0.5) * 0.4 * nl * exp(-dot(gSub * vec2(1.0, 1.7), gSub * vec2(1.0, 1.7)) * 12.0);
      }
      float f = fogged(hc, YW + (HEAD - q.y) * 5.5, vec2(q.x * 5.5, 5.5));
      col = mix(col, hc, ch);
      if (ch > 0.5) { g = hg; rp = 3; g.a *= step(f, 0.5); }
    }
  }

  vec3 cc = IO * (gAmb * 0.9 + gSunC * (0.25 + 0.6 * gSide)) + IO * gLit * 0.08;
  float gi, cy, dense, hz, bc;
  float hg = hangers(q, -1.0, dense, hz, bc);
  if (hg + dense > 0.0) {
    vec3 c = cc * 0.9;
    float f = fogged(c, -q.y * hz, vec2(q.x * hz, hz));
    col = mix(col, c, (dense * 0.15 + bc * 0.5) * (1.0 - f));
    if (hg > 0.35 && f < 0.5) { rp = 2; g = sg(c * 1.15, 3.0); }
  }
  float cv = cable(q, -1.0, gi, cy, bc);
  if (cv > 0.0) {
    vec3 c = cc;
    float f = fogged(c, cy, vec2(q.x * 2.0, 2.0));
    col = mix(col, c, bc * 0.7);
    rp = 2; g = sg(c * 1.25 + 0.02, gi); g.a *= step(f, 0.5);
  }

  float scx = (SX - 0.5) * gAsp;
  if (abs(q.x - scx) < 0.03) {
    float sd, sb;
    float y = -q.y * ZS;
    float c = tower((q.x - scx) * ZS, y, gCol * gAA * ZS, gRow * gAA * ZS, sd, sb);
    float cg = fineP ? 0.0 : c;
    if (c > 0.0) {
      vec3 tc = mix(towerCol(sd, sb, c, y), gHaze, 0.06 * gDay);
      float f = fogged(tc, y, vec2(scx * ZS, ZS));
      col = mix(col, tc, c);
      if (cg > 0.45) { rp = 2; g = sg(tc * 1.2 + 0.02, sb > 0.3 ? 8.0 : 3.0); g.a *= step(f, 0.5); }
    }
  }

  float sN = sAt(q.x, 1.0);
  if (sN > -0.4 && sN < 1.32) {
    float zN = zAt(sN, 1.0);
    float sF = sAt(q.x, -1.0);
    float zF = zAt(sF, -1.0);
    float yF = -YD / zF, yN = -YD / zN, yB = -(YD - TD) / zN;
    float rh = gRow * gAA;
    float c0 = q.y - 0.5 * rh, c1 = q.y + 0.5 * rh;
    float road = span(c0, c1, yF - 0.004 / zF, yN) / rh;
    float truss = span(c0, c1, yN, yB) / rh;
    float f = 0.0;
    if (road + truss > 0.0) {
      vec3 rc = vec3(0.2, 0.2, 0.22) * (gAmb + gSunC * max(0.0, sin(uSun.x)) * 0.9) + vec3(0.1, 0.06, 0.03) * gLit;
      vec3 tc = IO * (gAmb * 0.65 + gSunC * gSide * 0.8) + IO * gLit * 0.2;
      vec3 dc = (rc * road + tc * truss) / max(road + truss, 1e-3);
      dc = mix(dc, gHaze, 0.08 * gDay * smoothstep(1.0, 5.0, zN));
      f = fogged(dc, YD, vec2(xAt(sN, 0.0), zN));
      col = mix(col, dc, min(1.0, road + truss));
      if (road + truss > 0.5) {
        rp = 2;
        g = vec4(0.0);
        if (truss > road) {
          float panel = abs(sAt(q.x + gCol, 1.0) - sN) * 168.0;
          float tv = (q.y - yN) / (yB - yN);
          g = panel < 0.5 ? sg(tc * 1.3 + 0.02, (fract(sN * 168.0) < 0.5) == (tv < 0.5) ? 5.0 : 4.0) : sg(tc * 1.25, 8.0);
        }
        g.a *= step(f, 0.5);
      }
    }
    if (gLit > 0.0 && q.y > yF - 1.5 * gRow && q.y < yN + gRow) {
      float hr = uHour;
      float dens = 0.12 + 0.28 * smoothstep(5.0, 8.0, hr) * (1.0 - smoothstep(21.0, 24.0, hr))
        + 0.25 * bump(hr, 8.0, 1.2) + 0.25 * bump(hr, 17.5, 1.5);
      float tail = cars(q, 0.45, 1.0, dens);
      float head = cars(q, -0.45, -1.0, dens);
      float lamp = max(lamps(q, 1.05), lamps(q, -1.05) * 0.8);
      float k = gLit * (1.0 - f * 0.7);
      col += (vec3(1.0, 0.72, 0.38) * lamp + vec3(1.0, 0.16, 0.08) * tail + vec3(1.0, 0.95, 0.85) * head) * k * 0.3;
      float m = max(lamp * 0.8, max(tail, head)) * k;
      if (m > 0.3) {
        rp = 2;
        vec3 c = head >= max(tail, lamp) ? vec3(1.0, 0.97, 0.9) : tail >= lamp ? vec3(1.0, 0.22, 0.12) : vec3(1.0, 0.75, 0.42);
        g = sg(c * min(1.0, 0.4 + m), m > 0.75 && max(tail, head) > lamp ? 11.0 : 1.0);
      }
    }
  }

  float nc = gN.x;
  float nTow = 0.0;
  if (abs(q.x - nc) < 0.1) {
    float sd, sb;
    float y = -q.y;
    float c = tower(q.x - nc, y, gCol * gAA, gRow * gAA, sd, sb);
    nTow = c;
    if (c > 0.0) {
      vec3 tc = towerCol(sd, sb, c, y);
      float f = fogged(tc, y, vec2(nc, 1.0));
      col = mix(col, tc, c);
      if (c > 0.5 && !fineP) {
        float l = tower(q.x - nc - gCol, y, gCol, gRow, sd, sb), r = tower(q.x - nc + gCol, y, gCol, gRow, sd, sb);
        tower(q.x - nc, y, gCol, gRow, sd, sb);
        rp = 2;
        g = sb > 0.5 ? sg(tc * 1.22 + 0.02, 8.0) : min(l, r) < 0.5 ? sg(tc * 1.35 + 0.03 + gSunC * 0.35 * (1.0 - gBack) * smoothstep(0.5, 0.05, uSun.x), 3.0) : sg(tc * 0.82, h > 0.5 ? 3.0 : 2.0);
        g.a *= step(f, 0.5);
      }
    }
  }

  float calm = 1.0 - 0.5 * bump(uv.y, 0.5, 0.12) * bump(uv.x, 0.5, 0.2);
  hg = hangers(q, 1.0, dense, hz, bc) * (1.0 - nTow);
  dense *= 1.0 - nTow;
  bc *= 1.0 - nTow;
  if (hg + dense > 0.0) {
    vec3 c = cc;
    float f = fogged(c, -q.y * hz, vec2(q.x * hz, hz));
    col = mix(col, c, (dense * 0.18 + bc * 0.6 * calm) * (1.0 - f));
    if (hg > 0.35 && f < 0.5) { rp = 2; g = sg(mix(col, c * 1.3 + 0.03, calm), 3.0); }
  }
  cv = cable(q, 1.0, gi, cy, bc);
  if (cv > 0.0 && nTow < 0.3) {
    vec3 c = cc * 1.05;
    float f = fogged(c, cy, vec2(q.x, 1.0));
    col = mix(col, c, bc * 0.75);
    rp = 2; g = sg(c * 1.35 + 0.04, gi); g.a *= step(f, 0.5);
  }

  for (int i = 0; i < 2; i++) {
    vec2 lp = vec2(nc + (i == 0 ? -0.0505 : 0.0505), -YT - 0.02);
    vec2 d = (q - lp) / vec2(gCol, gRow);
    float r = length(d);
    vec2 lc = floor((lp + vec2(0.5 * gAsp, HZ)) / vec2(gCol, gRow));
    float blink = 0.55 + 0.45 * sin(t * 1.9 + float(i) * 0.3);
    col += vec3(1.0, 0.1, 0.05) * exp(-r * r * 1.5) * 0.4 * blink * (0.25 + 0.75 * (1.0 - gDay));
    if (cell == lc) { rp = 2; g = sg(vec3(1.0, 0.25, 0.15), blink > 0.5 ? 11.0 : 10.0); }
  }

  float cf = 0.0;
  if (uv.x < 0.26 && uv.y > 0.9) {
    float fg = 0.935 + 0.1 * pow(clamp(uv.x / 0.24, 0.0, 1.0), 1.5) - 0.015 * noise(vec2(uv.x * 50.0, 3.0));
    cf = clamp((uv.y - fg) * grid.y / gAA + 0.5, 0.0, 1.0);
  }
  if (cf > 0.0) {
    vec3 veg = mix(vec3(0.09, 0.13, 0.06), vec3(0.3, 0.24, 0.12), gDry * 0.8);
    vec3 c = veg * (gAmb * 0.8 + gSunC * 0.5 * gSide) * (0.7 + 0.5 * noise(pos * 0.4));
    col = mix(col, c, cf);
    if (cf > 0.5) { rp = 3; g = h > 0.45 ? lg(c * (h > 0.75 ? 1.5 : 0.6), h > 0.8 ? 5.0 : 2.0) : vec4(0.0); }
  }

  ramp = rp;
  back = col;
  return g;
}
`,
})
