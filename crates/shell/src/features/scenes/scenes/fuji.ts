import type { SceneSource } from '@/features/scenes/lib/renderer'
import { withWeather } from '@/features/scenes/lib/weather'

/**
 * Mt Fuji behind the Chureito Pagoda at the place's own time: blossom in April, red leaves in autumn, a snow cap by
 * the date, and trees that stir now and then.
 * Options: season and clouds (Auto by default, clouds then following live weather) and wind.
 */
export const FUJI: SceneSource = withWeather({
  fine: 3,
  ramps: [' .:-=+*#', " .'`,+*", ' .-_=|/\\#+^~', ' .,:;o*%&@'],
  glsl: `
const float CA = 7.0 / 12.0;
const float HZ = 0.575;
const float FACING = 3.5779;
const float KH = 0.75;
const float KV = 1.1;
const float FT = 0.15;
const float FH = 0.43;
const float Y0 = 0.17;
const float RS = 0.17;
const float RH = 0.05;
const float RT = 0.016;
const float UP = 0.02;
const float BASE = 0.97;

float A, CW, CH, DL, NIGHT, GUST, CLOUD, RA, FX, PGX, SNOW, DAY;
float LEAF, OPEN, BLOSS, DROP, BUD, AUT, PET, FALLS, WSNOW;
vec3 SUNV, SUNC, AMB, GREEN;

vec4 pick(vec3 c, float i, float n) { return vec4(c, (i + 0.5) / n); }

vec3 sunLight(float lift) {
  float a = uSun.x + lift;
  return mix(vec3(1.0, 0.4, 0.18), vec3(1.0, 0.93, 0.84), smoothstep(0.0, 0.35, a)) * smoothstep(-0.03, 0.1, a);
}

float seasonDay() {
  float o = uOpts.x;
  if (o < 0.12) return uYear * 365.0;
  return o < 0.37 ? 103.0 : o < 0.62 ? 200.0 : o < 0.87 ? 316.0 : 20.0;
}

// Fuji snow cap, 0 (bare) to 1 (full winter cap), by day of the year.
float snowCover(float d) {
  if (d < 120.0) return 1.0;
  if (d < 151.0) return mix(1.0, 0.8, (d - 120.0) / 31.0);
  if (d < 181.0) return mix(0.8, 0.22, (d - 151.0) / 30.0);
  if (d < 212.0) return mix(0.22, 0.1, (d - 181.0) / 31.0);
  if (d < 270.0) return mix(0.1, 0.06, (d - 212.0) / 58.0);
  if (d < 276.0) return mix(0.06, 0.2, (d - 270.0) / 6.0);
  if (d < 304.0) return mix(0.2, 0.38, (d - 276.0) / 28.0);
  if (d < 334.0) return mix(0.38, 0.82, (d - 304.0) / 30.0);
  return mix(0.82, 1.0, (d - 334.0) / 31.0);
}

void setup(vec2 grid, float t) {
  A = grid.x / grid.y * CA;
  CH = 1.0 / grid.y;
  CW = CA * CH;
  DL = daylight();
  NIGHT = 1.0 - smoothstep(0.06, 0.4, DL);
  float alt = uSun.x;
  RA = mod(uSun.y - FACING + 3.14159265, 6.28318531) - 3.14159265;
  SUNV = vec3(cos(alt) * sin(RA), cos(alt) * cos(RA), sin(alt));
  SUNC = sunLight(0.0) * wxSun();
  float tw = exp(-alt * alt / 0.02) * smoothstep(-0.2, -0.02, alt);
  AMB = mix(vec3(0.022, 0.027, 0.055), vec3(0.4, 0.47, 0.6), DL) + vec3(0.1, 0.04, 0.08) * tw;
  float w = uOpts.z < 0.25 ? 1.0 : uOpts.z < 0.75 ? 0.0 : 1.8;
  GUST = w * (0.12 + 0.88 * smoothstep(0.5, 0.85, noise(vec2(t * 0.06, 7.3))));
  float co = uOpts.y, live = uWeather.x >= 0.0 ? 0.75 * uWeather.x : 0.45;
  CLOUD = co < 0.17 ? live : co < 0.5 ? 0.45 : co < 0.83 ? 0.0 : 0.75;
  FX = A * 0.5 - 0.27;
  PGX = A - 0.2 + 0.08 * (1.0 - smoothstep(1.3, 1.7, A));
  float d = seasonDay();
  DAY = floor(d);
  SNOW = snowCover(d);
  OPEN = smoothstep(89.0, 97.0, d);
  BUD = smoothstep(80.0, 92.0, d) * (1.0 - OPEN);
  BLOSS = OPEN * (1.0 - smoothstep(118.0, 125.0, d));
  DROP = smoothstep(107.0, 121.0, d);
  float leafOut = smoothstep(108.0, 128.0, d);
  float shed = smoothstep(326.0, 343.0, d);
  GREEN = mix(vec3(0.44, 0.6, 0.27), vec3(0.15, 0.31, 0.15), smoothstep(148.0, 178.0, d));
  AUT = smoothstep(282.0, 304.0, d);
  LEAF = max(OPEN * (1.0 - DROP), leafOut) * (1.0 - shed);
  PET = OPEN * (1.0 - smoothstep(119.0, 127.0, d)) * (0.3 + 0.7 * smoothstep(103.0, 112.0, d));
  FALLS = smoothstep(312.0, 322.0, d) * (1.0 - smoothstep(336.0, 344.0, d));
  WSNOW = smoothstep(350.0, 358.0, d) + 1.0 - smoothstep(52.0, 64.0, d);
}

vec3 skyAt(vec2 p) {
  float alt = uSun.x;
  float h = clamp((HZ - p.y) / HZ, 0.0, 1.0);
  float blue = smoothstep(-0.22, -0.07, alt) * (1.0 - smoothstep(-0.02, 0.12, alt));
  vec3 zen = mix(vec3(0.008, 0.012, 0.035), vec3(0.15, 0.32, 0.6), DL);
  zen = mix(zen, vec3(0.05, 0.09, 0.24), blue * 0.55);
  vec3 hor = mix(vec3(0.028, 0.032, 0.07), vec3(0.6, 0.7, 0.82), DL);
  vec3 c = mix(hor, zen, pow(h, 0.55));
  float az = (p.x - A * 0.5) / KH;
  float side = 0.5 + 0.5 * cos(az - RA);
  float s3 = side * side * side;
  float tw = smoothstep(-0.2, -0.035, alt) * (1.0 - smoothstep(0.06, 0.32, alt));
  vec3 warm = mix(vec3(0.92, 0.28, 0.12), vec3(1.0, 0.66, 0.3), smoothstep(-0.07, 0.06, alt));
  c = mix(c, warm, exp(-h * mix(5.0, 2.0, s3)) * tw * s3 * 0.85);
  float anti = 1.0 - side;
  float venus = smoothstep(-0.12, -0.02, alt) * (1.0 - smoothstep(0.02, 0.1, alt));
  float belt = exp(-pow((h - 0.22) / 0.13, 2.0));
  c = mix(c, vec3(0.78, 0.52, 0.62) * mix(0.55, 1.0, DL), venus * belt * anti * 0.55);
  c = mix(c, c * vec3(0.7, 0.76, 0.95), venus * anti * exp(-h / 0.07) * 0.5);
  c = wxSky(c, p);
  vec2 sp = vec2(A * 0.5 + RA * KH, HZ - alt * KV);
  float d = length(p - sp);
  vec3 sc = mix(vec3(1.0, 0.45, 0.18), vec3(1.0, 0.9, 0.75), smoothstep(0.0, 0.35, alt));
  float glare = mix(1.0, 0.6, smoothstep(0.1, 0.5, alt));
  c += sc * (exp(-d * d / 0.004) * 0.45 + exp(-d / 0.12) * 0.22) * glare * smoothstep(-0.12, 0.0, alt) * wxClear();
  c += vec3(0.05, 0.034, 0.022) * exp(-h / 0.12) * NIGHT;
  return c;
}

vec4 skyLayer(vec2 p, vec2 cell, float t, inout int ramp, inout vec3 back) {
  vec3 c = skyAt(p);
  float alt = uSun.x;
  float cl = 0.0;
  if (CLOUD > 0.0) {
    float band = smoothstep(0.02, 0.12, p.y) * (1.0 - smoothstep(0.3, 0.5, p.y));
    float n = fbm(vec2(p.x * 1.6 + t * 0.004 + DAY * 3.1, p.y * 7.0));
    cl = smoothstep(1.0 - CLOUD * 0.55, 1.12 - CLOUD * 0.55, n + 0.1 * band) * band;
    float az = (p.x - A * 0.5) / KH;
    float side = 0.5 + 0.5 * cos(az - RA);
    vec3 lit = AMB * 0.95 + sunLight(0.04) * (0.3 + 0.7 * side * side) * 0.8 * wxSun() + vec3(0.03, 0.022, 0.016) * NIGHT;
    c = mix(c, wxCloud(lit), cl * 0.8);
  }
  back = c;
  vec2 sp = vec2(A * 0.5 + RA * KH, HZ - alt * KV);
  float sd = length(p - sp);
  if (sd < 0.024 && alt > -0.02 && alt < 0.2 && wxClear() > 0.5) {
    ramp = 0;
    float k = 1.0 - sd / 0.024;
    back = mix(back, vec3(1.0, 0.85, 0.6), k * 0.6);
    return vec4(mix(vec3(1.0, 0.6, 0.3), vec3(1.0, 0.97, 0.9), smoothstep(0.0, 0.3, alt)), 0.5 + 0.5 * k);
  }
  vec4 bolt = vec4(0.0);
  if (wxBolt(bolt, ramp)) return bolt;
  float h = hash21(cell);
  if (h > 0.985 + 0.015 * min(2.0 * wxG, 1.0) && NIGHT > 0.02 && cl < 0.35) {
    ramp = 1;
    float vis = NIGHT * smoothstep(0.02, 0.2, HZ - p.y) * (1.0 - cl * 2.5);
    float tw = 0.65 + 0.35 * sin(t * (0.7 + fract(h * 91.0) * 1.6) + h * 300.0);
    return pick(vec3(0.85, 0.9, 1.0) * vis * tw, fract(h * 53.0) > 0.85 ? 5.0 : 1.0, 7.0);
  }
  if (cl > 0.12) {
    ramp = 0;
    float n = noise(cell * vec2(0.35, 0.9) + vec2(t * 0.05, 0.0));
    return vec4(back * 1.18 + 0.01, cl * (0.12 + 0.35 * n));
  }
  return vec4(0.0);
}

float fujiW(float v) { return 0.035 + 0.48 * v + 1.4 * v * v * v; }

float snowAt(float v, float u) {
  float fing = noise(vec2(u * 7.0, 1.7));
  float line = SNOW * 0.47 + (fing * fing - 0.3) * (0.05 + 0.22 * SNOW)
    + 0.06 * SNOW * (noise(vec2(u * 19.0, 4.1)) - 0.5) + 0.012 * (noise(vec2(u * 40.0, v * 20.0)) - 0.5);
  line += smoothstep(0.66, 0.8, noise(vec2(u * 26.0, 2.0))) * 0.2 * (1.0 - SNOW);
  return smoothstep(line + 0.005, line - 0.005, v);
}

// Signed distance to Fuji's outline (screen units, positive inside) and the cell footprint across it.
float fujiDist(vec2 p, out float fw) {
  float dx = p.x - FX, ax = abs(dx);
  float v = (p.y - FT) / FH + smoothstep(0.1, 0.03, ax) * 0.02 * (noise(vec2(dx * 55.0, 1.3)) - 0.5);
  float vc = max(v, 0.0);
  float s = FH / (0.48 + 4.2 * vc * vc);
  float k = sqrt(1.0 + s * s);
  float side = (fujiW(vc) - ax) * s / k;
  float top = v * FH;
  fw = side < top ? (s * CW + CH) / k : CH;
  return min(side, top);
}

bool fujiLayer(vec2 p, vec2 cell, float t, float fd, float fw, inout int ramp, inout vec3 back, out vec4 g) {
  g = vec4(0.0);
  float dx = p.x - FX;
  float ax = abs(dx);
  float v = max((p.y - FT) / FH, 0.0);
  float w = fujiW(v);
  float u = clamp(dx / w, -1.0, 1.0);
  float dw = 0.48 + 4.2 * v * v;
  float len = sqrt(FH * FH + dw * dw);
  float sa = FH / len, ca = dw / len;
  vec3 n = vec3(u * sa, -sqrt(max(1.0 - u * u, 0.0)) * sa, ca);
  float diff = max(dot(n, SUNV), 0.0);
  float ef = 1.0 - v;
  vec3 sl = sunLight(0.03 * ef);
  float snow = snowAt(v, u);
  float rib = noise(vec2(u * 24.0, 0.5));
  vec3 rock = mix(vec3(0.36, 0.25, 0.27), vec3(0.09, 0.14, 0.15), smoothstep(0.5, 0.8, v)) * (0.85 + 0.3 * rib);
  vec3 alb = mix(rock, vec3(0.86, 0.89, 0.96) * (0.9 + 0.1 * rib), snow);
  vec3 lit = alb * (AMB * 0.72 + sl * diff * 0.95) + snow * vec3(0.02, 0.026, 0.045) * NIGHT;
  vec3 haze = skyAt(vec2(p.x, HZ - 0.06));
  lit = mix(lit, haze, (0.14 + 0.36 * smoothstep(0.2, 1.0, v)) * (0.3 + 0.7 * DL));
  back = lit;
  ramp = 2;
  if (NIGHT > 0.3 && DAY > 190.0 && DAY < 254.0 && v > 0.05 && v < 0.62) {
    float zz = abs(fract(v * 8.0) - 0.5) * 2.0;
    float tx = (-0.2 + 0.08 * v + 0.06 * (zz - 0.5)) * w;
    if (abs(dx - tx) < CW * 0.55) {
      float hh = hash21(vec2(cell.y, floor(t / 23.0 + cell.y * 0.37)));
      bool hut = hash21(vec2(cell.y, 3.0)) < 0.1;
      float hr = uHour;
      float climb = hr < 4.6 ? 1.0 : hr > 23.0 ? 0.4 : 0.0;
      float huts = (hr > 18.5 && hr < 21.0) || hr < 4.6 ? 1.0 : 0.0;
      float on = hut ? huts : step(hh, 0.55 * climb);
      if (on > 0.0) {
        vec3 lc = (hut ? vec3(1.0, 0.75, 0.45) : vec3(0.95, 0.92, 0.8)) * NIGHT * (0.55 + 0.25 * sin(t * 3.0 + hh * 50.0));
        back += lc * 0.08;
        ramp = 1;
        g = pick(lc, hut ? 5.0 : 1.0, 7.0);
        return true;
      }
    }
  }
  float s = FH / dw;
  if (fd < fw && v < 0.55) {
    float fade = 1.0 - smoothstep(0.2, 0.55, v);
    float gi = s > 0.55 ? (dx < 0.0 ? 6.0 : 7.0) : 2.0;
    g = pick(mix(lit, lit * 1.3 + 0.025, fade), gi, 12.0);
    return true;
  }
  float gx = u * dw / FH;
  float gi = abs(gx) < 0.45 ? 5.0 : (gx < 0.0 ? 6.0 : 7.0);
  if (snow > 0.2 && snow < 0.8) { g = pick(mix(lit, lit * 1.25 + 0.02, 0.8), gi, 12.0); return true; }
  float str = noise(vec2(u * 30.0, v * 2.0 + 0.3));
  if (snow >= 0.8 && str > 0.7) { g = pick(lit * 1.08 + 0.01, gi, 12.0); return true; }
  if (snow < 0.2 && v < 0.6 && hash21(cell + 11.0) > 0.93) { ramp = 0; g = vec4(lit * 1.3 + 0.01, 0.2); }
  return true;
}

float groundY(float x) {
  return 0.745 + 0.02 * noise(vec2(x * 5.0, 8.0)) - 0.05 * smoothstep(PGX - 0.6, PGX - 0.2, x);
}

float ridgeY(float x) { return 0.553 + 0.013 * noise(vec2(x * 3.5, 2.0)) + 0.005 * noise(vec2(x * 11.0, 5.0)); }

vec4 valley(vec2 p, vec2 cell, float t, float ry, inout int ramp, inout vec3 back) {
  float depth = clamp((p.y - ry) / 0.17, 0.0, 1.0);
  vec3 haze = skyAt(vec2(p.x, HZ - 0.05));
  float hz = (0.36 - 0.24 * depth) * (0.35 + 0.65 * DL);
  vec3 light = AMB * 0.9 + SUNC * max(SUNV.z, 0.0) * 0.9;
  float fb = ry + 0.02 + 0.008 * noise(vec2(p.x * 9.0, 1.0));
  if (p.y < fb) {
    back = mix(vec3(0.11, 0.19, 0.13) * light, haze, hz + 0.08);
    ramp = 3;
    return noise(cell * vec2(0.9, 1.3)) > 0.62 ? vec4(back * 1.3 + 0.008, 0.3) : vec4(0.0);
  }
  float row = cell.y;
  float rh = hash11(row * 1.7 + 0.3);
  float lw = 2.0 + floor(rh * 3.0);
  float shift = floor(rh * 11.0);
  float lot = floor((cell.x + shift) / lw);
  float inLot = cell.x + shift - lot * lw;
  float bh = hash21(vec2(lot, row));
  float h2 = hash21(vec2(lot * 1.3, row + 7.0));
  float dens = 0.3 + 0.5 * smoothstep(0.3, 0.7, noise(vec2(p.x * 5.0, p.y * 14.0)));
  bool bld = bh < dens;
  vec3 alb = bld
    ? (h2 < 0.55 ? vec3(0.54, 0.54, 0.52) : h2 < 0.75 ? vec3(0.44, 0.46, 0.5) : h2 < 0.9 ? vec3(0.5, 0.42, 0.37) : vec3(0.36, 0.42, 0.49))
    : vec3(0.14, 0.22, 0.14);
  alb = mix(alb, vec3(0.82, 0.84, 0.88), WSNOW * (bld ? 0.45 : 0.6));
  vec3 c = mix(alb * light, haze, hz);
  vec3 wall = mix(alb * 0.7 * light, haze, hz);
  vec3 green = mix(vec3(0.16, 0.24, 0.15) * light * (0.8 + 0.4 * hash21(cell + floor(gSub * 3.0 + 1.5))), haze, hz);
  back = bld ? (gSub.y < -0.1 ? c : wall) : green;
  if (bld && inLot < 0.5 && gSub.x < -0.1) back = green;
  float road = ry + 0.06 + 0.022 * sin(p.x * 2.4 + 0.8);
  bool onRoad = abs(p.y - road) < CH * 0.5;
  if (NIGHT > 0.0) {
    float sched = uHour < 5.0 ? 0.45 : uHour > 22.0 ? mix(1.0, 0.45, (uHour - 22.0) / 2.0) : 1.0;
    if (onRoad && mod(cell.x, 3.0) < 1.0) {
      vec3 lc = vec3(1.0, 0.62, 0.26) * NIGHT;
      back += lc * 0.14 * max(0.0, 1.0 - length(gSub) * 1.8);
      ramp = 1;
      return pick(lc * 0.9, 1.0, 7.0);
    }
    float epoch = floor(t / 47.0 + bh * 9.0);
    float on = hash21(vec2(lot + epoch * 0.37, row + 3.0));
    if (bld && inLot == floor(h2 * lw) && on < 0.6 * sched * NIGHT) {
      float k = hash21(vec2(lot, row + 5.0));
      vec3 lc = k < 0.65 ? vec3(1.0, 0.76, 0.42) : k < 0.9 ? vec3(0.9, 0.93, 1.0) : vec3(0.6, 0.95, 0.9);
      float tw = 0.7 + 0.3 * sin(t * (0.8 + h2 * 2.5) + bh * 40.0) * (1.0 - depth * 0.6);
      lc *= tw * NIGHT * (0.55 + 0.45 * depth);
      back += lc * 0.2 * max(0.0, 1.0 - length(gSub) * 1.8);
      ramp = 1;
      return pick(lc, k > 0.8 ? 5.0 : 1.0, 7.0);
    }
  }
  ramp = 2;
  if (onRoad) return pick(back * 1.25, 2.0, 12.0);
  if (!bld) return noise(cell * 0.8) > 0.6 ? pick(back * 0.8, 1.0, 12.0) : vec4(0.0);
  float gi = h2 < 0.3 ? 10.0 : h2 < 0.8 ? 4.0 : 2.0;
  return pick(mix(back, c * 1.1 + 0.01, 0.7), gi, 12.0);
}

float wOf(float k) { return 0.2 + 0.026 * k; }
float bOf(float k) { return 0.092 + 0.013 * k; }

bool pagoda(vec2 p, vec2 cell, float t, inout vec3 col, out vec4 g) {
  g = vec4(0.0);
  float dx = p.x - PGX, ax = abs(dx), y = p.y;
  if (y < 0.02) return false;
  float sd = dx < 0.0 ? -1.0 : 1.0;
  vec3 fl = vec3(1.0, 0.6, 0.36) * NIGHT * 0.22;
  vec3 red = vec3(0.68, 0.16, 0.1);
  float spireBase = Y0 - RH;
  if (y < spireBase) {
    float hw = y < 0.042 ? 0.006 : y < 0.098 ? 0.011 + 0.005 * (y - 0.042) / 0.056 : 0.022;
    if (ax > hw) return false;
    vec3 bronze = vec3(0.26, 0.27, 0.22);
    vec3 c = bronze * (AMB * 0.9 + SUNC * max(dot(normalize(vec3(dx / hw * 0.5, -0.85, 0.15)), SUNV), 0.0) + fl);
    if (y >= 0.042 && y < 0.098) c *= 0.75 + 0.5 * step(0.5, fract((y - 0.042) / 0.0095));
    col = c;
    if (y < 0.042) g = pick(c * 1.7 + vec3(0.08, 0.06, 0.02), 10.0, 12.0);
    else if (y < 0.098) g = pick(c * 1.5 + 0.03, 4.0, 12.0);
    else g = pick(c * 1.4 + 0.02, 8.0, 12.0);
    return true;
  }
  if (y >= BASE) {
    float pw = bOf(4.0) + 0.06;
    if (ax > pw) return false;
    vec3 stone = vec3(0.45, 0.43, 0.4) * (1.0 - 0.25 * step(0.5, fract((y - BASE) / 0.012)));
    if (ax < 0.045) stone *= 0.8 + 0.25 * step(0.5, fract((y - BASE) / 0.006));
    vec3 c = stone * (AMB * 0.9 + SUNC * max(SUNV.z * 0.6 - SUNV.y * 0.5, 0.0) * 0.8) + stone * fl;
    col = c;
    g = pick(c * 1.3 + 0.01, ax < 0.045 ? 3.0 : 4.0, 12.0);
    return true;
  }
  float k = min(floor((y - spireBase) / RS), 4.0);
  float yk = Y0 + k * RS;
  float wk = wOf(k), bk = bOf(k);
  float bodyTop = yk - RH;
  float above = k > 0.0 ? bOf(k - 1.0) : 0.022;
  float r = clamp((ax - bk * 0.85) / (wk - bk * 0.85), 0.0, 1.0);
  float yt = bodyTop + RH * (1.0 - pow(1.0 - r, 2.4)) - UP * r * r * r;
  float ye = yk + RT - UP * pow(ax / wk, 4.0);
  ye = max(ye, yt + CH * 1.1);
  vec3 copper = vec3(0.3, 0.53, 0.47);
  if (ax < wk && y >= yt && y < ye) {
    bool fascia = y >= ye - RT * 0.7;
    vec3 nrm = fascia ? vec3(dx / wk * 0.4, -0.95, 0.1) : vec3(dx / wk * 0.7, -0.45, 0.75);
    float diff = max(dot(normalize(nrm), SUNV), 0.0);
    vec3 alb = fascia ? vec3(0.42, 0.62, 0.56) : copper * (1.0 - 0.16 * step(0.7, fract(dx / 0.0125)));
    vec3 c = alb * (AMB * 0.85 + SUNC * diff * 1.05 + fl * 0.6);
    col = c;
    float slope = (2.4 * RH * pow(1.0 - r, 1.4) - 3.0 * UP * r * r) / (wk - bk * 0.85) * CA;
    if (y - yt < CH && ax > above && r < 0.85) {
      float gi = slope > 0.45 ? (sd < 0.0 ? 6.0 : 7.0) : slope < -0.3 ? (sd < 0.0 ? 7.0 : 6.0) : 3.0;
      g = pick(c * 1.35 + 0.02, gi, 12.0);
    } else if (fascia) {
      g = pick(c * 1.3 + 0.02, r > 0.93 ? 11.0 : 2.0, 12.0);
    } else {
      g = pick(c * 1.15, mod(cell.y, 2.0) < 1.0 ? 4.0 : 2.0, 12.0);
    }
    return true;
  }
  float ue = 0.022;
  if (y >= ye && y < ye + ue && ax < wk - 0.024) {
    float rafter = step(0.5, fract(dx / 0.008));
    vec3 c = red * (0.55 + 0.25 * rafter) * (AMB * 0.6 + SUNC * 0.08 + fl * 1.5);
    col = c;
    g = mod(cell.x, 2.0) < 1.0 ? pick(c * 1.6 + 0.01, 5.0, 12.0) : vec4(0.0);
    return true;
  }
  float nextTop = yk - RH + RS;
  float rail = 0.022;
  if (y >= nextTop - rail && y < nextTop && ax < bk + 0.022) {
    float post = step(0.75, fract(dx / 0.018));
    float bar = step(y, nextTop - rail + 0.006);
    vec3 alb = mix(red * 0.55, red, max(post, bar));
    vec3 c = alb * (AMB * 0.9 + SUNC * max(dot(normalize(vec3(dx / bk * 0.3, -0.95, 0.1)), SUNV), 0.0) + fl);
    col = c;
    g = pick(red * (AMB * 0.9 + SUNC * 0.5 + fl) * 1.35 + 0.02, mod(cell.x, 3.0) < 1.0 ? 9.0 : 2.0, 12.0);
    return true;
  }
  if (y >= ye && ax < bk) {
    vec3 nrm = normalize(vec3(dx / bk * 0.3, -0.94, 0.0));
    vec3 light = AMB * 0.9 + SUNC * max(dot(nrm, SUNV), 0.0) * 0.75 + fl * (0.8 + 0.4 * (y - yk) / RS);
    float shade = 1.0 - 0.35 * smoothstep(ye + 0.03, ye, y);
    bool pillar = abs(ax - bk + CW * 0.6) < CW * 0.6 || abs(ax - bk / 3.0) < CW * 0.6;
    bool door = ax < bk / 3.0;
    float mid = (ye + ue + nextTop - rail) * 0.5;
    bool beam = abs(y - mid) < 0.004;
    float lattice = max(step(0.78, fract(dx / 0.009)), step(0.78, fract(y / 0.012)));
    vec3 alb = pillar || (beam && !door) ? red : door ? vec3(0.5, 0.13, 0.08) * (1.0 - 0.35 * lattice) : vec3(0.86, 0.8, 0.7);
    vec3 c = alb * light * shade;
    col = c;
    if (pillar) g = pick(c * 1.3 + 0.02, 5.0, 12.0);
    else if (door) g = pick(vec3(0.5, 0.13, 0.08) * light * shade * 1.5 + 0.02, 8.0, 12.0);
    else g = mod(cell.y, 3.0) < 1.0 ? pick(c * 0.85, 2.0, 12.0) : vec4(0.0);
    return true;
  }
  return false;
}

bool conifers(vec2 p, vec2 cell, float t, inout int ramp, inout vec3 col, out vec4 g) {
  g = vec4(0.0);
  if (p.y > groundY(p.x) + 0.01) return false;
  bool hit = false, tip = false;
  float side = 0.0;
  for (int i = 0; i < 6; i++) {
    float fi = float(i);
    float x0 = PGX - 0.47 + fi * 0.06 + 0.025 * (hash11(fi * 3.1 + 2.0) - 0.5);
    float top = 0.5 + 0.08 * hash11(fi * 7.3 + 1.0) + (fi > 3.5 ? 0.04 : 0.0);
    float dy = p.y - top;
    if (dy < 0.0) continue;
    float tier = fract(dy * 24.0 + hash11(fi));
    float w = dy * (0.26 + 0.14 * tier) + 0.003;
    if (abs(p.x - x0) < w) { hit = true; side = (p.x - x0) / w; if (dy < CH * 1.2) tip = true; }
  }
  if (!hit) return false;
  float lit = max(dot(normalize(vec3(side * 0.7, -0.7, 0.3)), SUNV), 0.0);
  vec3 c = vec3(0.07, 0.15, 0.1) * (AMB * 0.9 + SUNC * lit * 0.9) + vec3(0.02, 0.012, 0.008) * NIGHT;
  c = mix(c, skyAt(vec2(p.x, HZ - 0.05)), 0.12 * DL);
  col = c;
  if (tip) { ramp = 2; g = pick(c * 1.6 + 0.01, 10.0, 12.0); return true; }
  ramp = 3;
  float n = noise(cell * vec2(0.8, 1.1));
  if (n > 0.55) g = vec4(c * 1.45 + 0.01, 0.25 + 0.2 * n);
  return true;
}

float sway(float id, float t) {
  return (0.0015 + 0.006 * GUST) * sin(t * (1.3 + 0.4 * hash11(id)) + id * 2.3) + 0.004 * GUST;
}

// Nearest crown of a row: best and second-best distance (1 = crown edge), its centre, id and swayed point.
void crowns(int row, vec2 p, float t, float en, inout float best, inout float second, inout vec3 bc, inout float bid, inout vec2 bq, inout float trunk) {
  float lotw = row == 0 ? 0.3 : 0.14;
  float l0 = floor(p.x / lotw);
  for (int i = -1; i <= 1; i++) {
    float l = l0 + float(i);
    float id = l + float(row) * 100.0;
    float h1 = hash11(id * 1.37 + 0.2), h2 = hash11(id * 2.71 + 4.0), h3 = hash11(id * 0.93 + 9.0);
    if (row == 1 && h3 < 0.12) continue;
    float cx = (l + 0.5 + 0.45 * (h1 - 0.5)) * lotw;
    float tall = row == 1 ? 0.05 * (1.0 - smoothstep(0.1, 0.4, cx)) : 0.0;
    vec3 c = row == 0
      ? vec3(cx, 1.0 + 0.06 * h2, 0.19 + 0.09 * h3)
      : vec3(cx, 0.8 + 0.07 * (h2 - 0.5) - tall, 0.085 + 0.07 * h3 + tall);
    float k = clamp((c.y + c.z - p.y) / (2.0 * c.z), 0.0, 1.0);
    vec2 q = vec2(p.x - sway(id, t) * k, p.y);
    float d = length((q - c.xy) / c.z * vec2(1.0, 1.25)) + en;
    if (d < best) { second = best; best = d; bc = c; bid = id; bq = q; }
    else if (d < second) second = d;
    float tw = (row == 0 ? 0.013 : 0.0075) * (1.0 + 0.6 * max(p.y - c.y, 0.0) / c.z);
    if (p.y > c.y + 0.4 * c.z && abs(q.x - c.x - (h1 - 0.5) * 0.25 * (p.y - c.y)) < tw) trunk = min(trunk, float(row));
  }
}

// Topmost clump of blossom or leaves at q: xy offset inside it, z its height (0 in a gap), w its hash.
vec4 clump(vec2 q, float t) {
  vec2 g = q / vec2(0.048, 0.036);
  vec2 i0 = floor(g);
  vec4 top = vec4(0.0);
  float key = -1.0;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 id = i0 + vec2(float(i), float(j));
      float h = hash21(id);
      vec2 c = id + 0.5 + 0.5 * (vec2(h, hash21(id + 5.3)) - 0.5);
      c.x += GUST * 0.1 * sin(t * 2.6 + h * 30.0);
      vec2 o = (g - c) / (0.62 + 0.3 * hash21(id + 9.1));
      float z = 1.0 - dot(o, o);
      if (z > 0.0 && z * 0.7 + h * 0.5 > key) { key = z * 0.7 + h * 0.5; top = vec4(o, z, h); }
    }
  }
  return top;
}

float trees(vec2 p, float t, out vec3 tb, out vec4 tg, out int tr) {
  tb = vec3(0.0); tg = vec4(0.0); tr = 3;
  float en = (0.65 * noise(p * vec2(7.0, 6.0)) + 0.35 * noise(p * vec2(15.0, 12.0)) - 0.5) * 0.4;
  float best = 1e3, second = 1e3, bid = 0.0, trunk = 9.0;
  vec3 bc = vec3(0.0);
  vec2 bq = p;
  crowns(0, p, t, en, best, second, bc, bid, bq, trunk);
  float front = best, occl = 0.0;
  if (best >= 1.0) {
    best = 1e3; second = 1e3;
    crowns(1, p, t, en, best, second, bc, bid, bq, trunk);
    occl = 1.0 - smoothstep(1.0, 1.35, front);
    if (best >= 1.0) {
      if (trunk > 1.5) return 0.0;
      tb = vec3(0.16, 0.12, 0.11) * (AMB * 0.8 + SUNC * 0.3) * (1.0 - 0.4 * occl);
      tr = 2;
      tg = pick(tb * 1.4, 5.0, 12.0);
      return 1.0;
    }
  }
  vec2 o = (bq - bc.xy) / bc.z * vec2(1.0, 1.25);
  float h = hash11(bid * 3.3 + 1.0);
  float seam = 1.0 - smoothstep(0.0, 0.18, second - best);
  vec4 cl = clump(bq + h * 3.7, t);
  float z = cl.z;
  vec3 bn = vec3(cl.x, -sqrt(z), -cl.y);
  vec3 cn = vec3(o.x, -sqrt(max(1.0 - dot(o, o), 0.05)), -o.y);
  vec3 nrm = normalize(cn * 0.7 + bn);
  float diff = max(dot(nrm, SUNV), 0.0);
  float ao = (0.6 + 0.4 * sqrt(z)) * (1.0 - 0.18 * seam) * (1.0 - 0.4 * occl);
  float fol = z > 0.0 ? smoothstep(1.0 - LEAF - 0.08, 1.0 - LEAF + 0.08, cl.w * 0.85 + 0.15 * (1.0 - best)) : 0.0;
  float ah = clamp(h + 0.4 * (cl.w - 0.5), 0.0, 1.0);
  vec3 aut = mix(mix(vec3(0.74, 0.13, 0.07), vec3(0.88, 0.38, 0.08), smoothstep(0.15, 0.55, ah)), vec3(0.88, 0.64, 0.14), smoothstep(0.55, 0.95, ah));
  float turn = clamp(AUT * 1.6 - h * 0.6, 0.0, 1.0);
  vec3 leaf = mix(GREEN, mix(vec3(0.6, 0.55, 0.2), aut, smoothstep(0.3, 0.8, turn)), smoothstep(0.0, 0.5, turn));
  leaf *= 0.9 + 0.2 * fract(cl.w * 7.0);
  float pink = BLOSS * smoothstep(DROP - 0.12, DROP + 0.12, fract(cl.w * 13.7));
  vec3 blossom = mix(vec3(0.95, 0.68, 0.79), vec3(0.98, 0.86, 0.9), fract(cl.w * 5.1) * 0.6 + h * 0.4);
  vec3 alb = mix(leaf, blossom, pink);
  vec3 amb = mix(AMB, vec3(dot(AMB, vec3(0.333))), 0.35 * pink);
  vec3 lit = alb * ao * (amb * 0.8 + SUNC * (0.15 + 0.85 * diff) * mix(0.72, 0.85, pink)) + alb * SUNC * 0.14 * pink;
  lit += alb * vec3(0.3, 0.14, 0.18) * pink * NIGHT * 0.3 * ao;
  vec3 deep = mix(leaf, blossom, BLOSS * (1.0 - DROP)) * (AMB * 0.32 + SUNC * 0.08) * (1.0 - 0.3 * occl);
  vec3 bark = vec3(0.2, 0.15, 0.14) * (AMB * 0.9 + SUNC * diff * 0.5);
  vec3 twigs = mix(bark, vec3(0.45, 0.25, 0.28) * (AMB + SUNC * 0.4), BUD * 0.6);
  float limb = 0.0, twig = 0.0, ang = 0.0;
  if (LEAF < 0.98) {
    vec2 b = bq - vec2(bc.x, bc.y + bc.z * 0.75);
    float dist = length(b) / bc.z;
    ang = atan(b.x, -b.y);
    float arch = ang * (1.0 - 0.3 * min(dist, 1.2));
    bool near = bid < 50.0;
    float m1 = near ? 2.2 : 3.2;
    float f1 = arch * m1 + 0.6 * noise(vec2(dist * 2.5, h * 20.0)) + h * 6.0;
    float d1 = abs(fract(f1 + 0.5) - 0.5) / m1 * length(b);
    float w1 = mix(near ? 0.012 : 0.008, 0.003, clamp(dist, 0.0, 1.0));
    float f2 = arch * 8.0 + 0.9 * noise(vec2(dist * 4.0, h * 30.0 + 7.0)) + h * 3.0;
    float d2 = abs(fract(f2 + 0.5) - 0.5) / 8.0 * length(b);
    float w2 = near ? 0.0 : 0.0018 * smoothstep(0.45, 0.65, dist);
    limb = max(1.0 - smoothstep(w1, w1 + CW * 0.6, d1), (1.0 - smoothstep(w2, w2 + CW * 0.45, d2)) * 0.55);
    twig = smoothstep(0.58, 0.7, noise(bq * vec2(55.0, 40.0) + h * 5.0)) * smoothstep(0.3, 0.9, dist) * smoothstep(1.0, 0.6, best);
  }
  float edgeFade = smoothstep(1.0, 0.7, best);
  float dense = LEAF * (z > 0.0 ? 1.0 : 0.92);
  float trunkIn = trunk < 0.5 || (trunk < 1.5 && front >= 1.0) ? 1.0 : 0.0;
  limb = max(limb, trunkIn);
  float cover = max(fol, max(dense, (1.0 - dense) * max(limb * 0.6, 0.1 * edgeFade + 0.3 * twig)));
  vec3 under = mix(mix(twigs, bark * 0.75, limb), deep, dense);
  tb = mix(under, lit, fol);
  if (fol > 0.5) {
    float a = smoothstep(0.28, 1.0, sqrt(z) * (0.3 + 0.7 * max(dot(nrm, vec3(-0.33, -0.55, 0.77)), 0.0))) * (1.0 - 0.5 * seam);
    tg = vec4(lit * (1.14 + 0.12 * pink) + 0.012, a);
  } else if (limb > 0.5 && LEAF < 0.98) {
    tr = 2;
    tg = pick(bark * 0.6, abs(ang) < 0.3 ? 5.0 : ang > 0.0 ? 6.0 : 7.0, 12.0);
  } else if (twig > 0.5 && dense < 0.5) {
    tr = 1;
    tg = pick(twigs * 0.75, 4.0, 7.0);
  }
  return cover;
}

float particle(vec2 p, float t, float amount, out float ph) {
  ph = 0.0;
  for (int k = 0; k < 2; k++) {
    float fk = float(k);
    float sz = 0.1 + 0.05 * fk;
    vec2 q = p + vec2(0.04 + 0.02 * fk, -0.022 - 0.01 * fk) * t;
    vec2 id = floor(q / sz);
    float h = hash21(id + fk * 37.0);
    if (h > amount) continue;
    vec2 off = vec2(hash21(id + 3.1), hash21(id + 7.7)) * 0.7 + 0.15;
    float phase = t * (1.5 + h * 2.0) + h * 40.0;
    vec2 pos = (id + off) * sz + vec2(0.008 * sin(phase), 0.005 * cos(phase * 0.7));
    vec2 dd = (q - pos) / vec2(CW, CH);
    if (abs(dd.x) < 0.5 && abs(dd.y) < 0.5) { ph = phase; return 1.0; }
  }
  return 0.0;
}

vec4 hillside(vec2 p, vec2 cell, inout int ramp, inout vec3 back) {
  float d = DAY;
  vec3 dry = vec3(0.4, 0.33, 0.23), lush = vec3(0.17, 0.28, 0.12);
  float green = smoothstep(80.0, 110.0, d) * (1.0 - smoothstep(290.0, 330.0, d));
  vec3 alb = mix(dry, lush, green) * (0.8 + 0.4 * noise(p * vec2(30.0, 20.0)));
  alb = mix(alb, vec3(0.84, 0.86, 0.92) * (0.9 + 0.1 * noise(p * vec2(18.0, 9.0))), WSNOW * 0.92);
  float shrub = smoothstep(0.68, 0.72, 0.65 * noise(p * vec2(8.0, 13.0) + 4.0) + 0.35 * noise(p * vec2(17.0, 27.0)));
  alb = mix(alb, vec3(0.08, 0.15, 0.08) * (0.8 + 0.4 * noise(p * vec2(40.0, 30.0))), shrub);
  float diff = max(dot(normalize(vec3(0.0, 0.45, 0.9)), SUNV), 0.0);
  back = alb * (AMB * 0.8 + SUNC * diff * 0.85) * (0.8 + 0.2 * smoothstep(0.75, 1.0, p.y)) * mix(1.0, 0.5, LEAF);
  ramp = 3;
  float n = hash21(cell + 17.0);
  if (shrub > 0.5) return n > 0.4 ? vec4(back * 1.5 + 0.01, 0.3 + 0.3 * n) : vec4(0.0);
  return n > 0.7 ? vec4(back * 1.25 + 0.01, 0.1 + 0.15 * n) : vec4(0.0);
}

vec4 behind(vec2 p, vec2 cell, float t, inout int ramp, inout vec3 back) {
  vec4 g;
  if (p.x > PGX - 0.55 && p.y > 0.47 && conifers(p, cell, t, ramp, back, g)) return g;
  if (p.y > groundY(p.x)) return hillside(p, cell, ramp, back);
  float ry = ridgeY(p.x);
  if (p.y > ry) return valley(p, cell, t, ry, ramp, back);
  if (p.y > FT - 0.02) {
    float fw;
    float fd = fujiDist(p, fw);
    float fc = clamp(0.5 + fd * uFine / fw, 0.0, 1.0);
    if (fc > 0.0) {
      fujiLayer(p, cell, t, fd, fw, ramp, back, g);
      if (fc < 1.0) {
        int r2 = 0;
        vec3 b2;
        vec4 g2 = skyLayer(p, cell, t, r2, b2);
        back = mix(b2, back, fc);
        if (fc < 0.5) { g = g2; ramp = r2; }
      }
      return g;
    }
  }
  return skyLayer(p, cell, t, ramp, back);
}

vec4 view(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  setup(grid, t);
  vec2 uv = (cell + 0.5 + gSub) / grid;
  vec2 p = vec2(uv.x * A, uv.y);
  vec4 g;
  if (p.x > PGX - 0.33 && pagoda(p, cell, t, back, g)) {
    ramp = 2;
  } else {
    vec3 tb;
    vec4 tg = vec4(0.0);
    int tr = 3;
    float cover = p.y > 0.6 ? trees(p, t, tb, tg, tr) : 0.0;
    if (cover < 0.999) {
      g = behind(p, cell, t, ramp, back);
      back = mix(back, tb, cover);
      if (tg.a > 0.0) { g = tg; ramp = tr; }
      else if (cover > 0.85) g = vec4(0.0);
    } else {
      back = tb; g = tg; ramp = tr;
    }
  }
  float amount = (PET * 0.2 + FALLS * 0.1) * (0.3 + 0.7 * smoothstep(0.25, 0.75, p.y)) * (1.0 + 0.6 * GUST);
  if (uFine < 1.5 && amount > 0.0) {
    float ph;
    if (particle(p, t, amount, ph) > 0.0) {
      vec3 pc = PET > FALLS ? vec3(1.0, 0.84, 0.9) : (fract(ph * 0.37) < 0.5 ? vec3(0.9, 0.32, 0.12) : vec3(0.95, 0.62, 0.18));
      pc *= AMB * 0.9 + SUNC * 0.7 + 0.06;
      ramp = 1;
      return pick(pc, 2.0 + floor(mod(ph * 0.5, 3.0)), 7.0);
    }
  }
  return g;
}
`,
})
