import type { SceneSource } from '@/features/scenes/lib/renderer'

/** Ribbons of light over a treeline, mirrored in water among ice floes, with the odd red top and meteor. */
export const AURORA: SceneSource = {
  ramps: [' .:|!1', ' .+*', ' .vVA#', ' .-~='],
  glsl: `
const float HORIZON = 0.62;
const float CELL_ASPECT = 7.0 / 12.0;

vec3 sky(float y) { return mix(vec3(0.016, 0.03, 0.075), vec3(0.05, 0.1, 0.2), pow(smoothstep(0.0, HORIZON, y), 2.0)); }

float treeTop(float col, float x) {
  float top = 0.008 + 0.012 * fbm(vec2(x * 5.0, 2.0));
  float lot = floor(col / 3.0);
  for (float i = -1.0; i <= 1.0; i += 1.0) {
    float l = lot + i;
    float h = 0.02 + 0.07 * hash11(l * 1.7) * hash11(l + 31.0);
    float centre = l * 3.0 + 1.0 + floor(hash11(l + 5.0) * 2.0);
    top = max(top, h * (1.0 - abs(col - centre) * 0.4));
  }
  return HORIZON - top;
}

vec2 ribbon(float s, float k, float t) {
  float th = s * 5.0 - t * 0.42 + k * 2.1;
  float curl = 0.6 * (noise(vec2(s * 0.9 - t * 0.085 + k * 9.0, t * 0.14 + k * 3.0)) - 0.5);
  return vec2(
    s - curl * sin(th) - 0.1 * sin(s * 1.3 + t * 0.12 + k * 4.0),
    0.21 + 0.13 * k + 0.13 * abs(curl) * sin(th) + 0.035 * sin(s * 1.7 + t * 0.15 + k * 1.7)
      + 0.012 * sin(s * 7.0 - t * 0.5 + k)
  );
}

float redOf(float x, float k, float t) {
  return smoothstep(0.62, 0.74, noise(vec2(t * 0.03, 3.7)))
    * smoothstep(0.5, 0.7, noise(vec2(x * 0.9 + k * 13.0 - t * 0.012, t * 0.02 + k * 7.0)));
}

float glowOf(float s, float k, float t) {
  return smoothstep(0.3, 0.75, noise(vec2(s * 2.2 - t * 0.35 + k * 7.0, t * 0.25 + k * 3.0)))
    * (0.6 + 0.7 * noise(vec2(t * 0.45, k * 17.0)));
}

const int STEPS = 96;

vec3 aurora(vec2 p, float t, float px, float aspect, float soft, out float a, out float edge) {
  vec3 light = vec3(0.0);
  a = 0.0;
  edge = 0.0;
  float ds = (aspect + 2.0) / float(STEPS);
  for (int j = 0; j < 3; j++) {
    float k = float(j);
    float gain = k > 1.5 ? 0.45 : 1.0 - 0.15 * k;
    vec2 prev = ribbon(-1.0, k, t);
    float near = 1e9, nearS = 0.0;
    for (int i = 1; i <= STEPS; i++) {
      float s = -1.0 + ds * float(i);
      vec2 cur = ribbon(s, k, t);
      vec2 ab = cur - prev, ap = p - prev;
      float u = clamp(dot(ap, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
      vec2 off = ap - ab * u;
      if (dot(off, off) < near) { near = dot(off, off); nearS = s - ds * (1.0 - u); }
      if ((p.x - prev.x) * (p.x - cur.x) <= 0.0 && cur.x != prev.x) {
        float v = (p.x - prev.x) / (cur.x - prev.x);
        float d = mix(prev.y, cur.y, v) - p.y;
        if (d > 0.0) {
          float at = s - ds * (1.0 - v);
          float glow = glowOf(at, k, t);
          float fine = smoothstep(0.2, 0.8, noise(vec2(at * 55.0 + t * 0.5, t * 0.3 + k * 11.0)));
          float red = k > 1.5 ? 0.0 : redOf(at, k, t);
          float len = 0.02 + (0.17 - 0.03 * k) * glow * (0.3 + 0.7 * fine) + 0.1 * red;
          float r = exp(-d / len) * (0.25 + 0.75 * fine) * smoothstep(0.0, 0.14, p.y) * (0.2 + 0.8 * glow)
            * (1.0 + red) * gain;
          vec3 c = mix(vec3(0.1, 0.92, 0.78), vec3(0.12, 0.72, 0.5), smoothstep(0.04, 0.18, d));
          c = mix(c, vec3(0.25, 0.45, 1.0), smoothstep(0.6, 0.8, noise(vec2(at * 1.5 + k * 31.0, t * 0.12))) * 0.8);
          c = k > 1.5
            ? mix(c, vec3(0.45, 0.4, 1.0), 0.7)
            : mix(c, vec3(0.95, 0.22, 0.38), red * smoothstep(0.03, 0.13, d));
          light += c * r;
          a += r;
        }
      }
      prev = cur;
    }
    float w = px * (0.8 + soft);
    float line = exp(-near / (w * w)) * (0.5 + 0.5 * glowOf(nearS, k, t)) * gain;
    light += (k > 1.5 ? vec3(0.52, 0.58, 0.98) : vec3(0.7, 1.0, 0.95)) * line;
    a += line;
    edge += line;
  }
  return light;
}

float meteor(vec2 p, float t, float aspect, float px) {
  float e = floor(t / 8.0);
  if (hash11(e * 7.13 + 1.0) > 0.25) return 0.0;
  float dur = 0.6 + 0.5 * hash11(e * 3.7 + 2.0);
  float s = (t - e * 8.0 - hash11(e * 1.9 + 3.0) * (8.0 - dur)) / dur;
  if (s < 0.0 || s > 1.0) return 0.0;
  float ang = 0.2 + 0.4 * hash11(e * 2.9 + 5.0);
  vec2 dir = vec2(hash11(e * 5.3 + 4.0) > 0.5 ? cos(ang) : -cos(ang), sin(ang));
  vec2 start = vec2((0.15 + 0.7 * hash11(e * 4.1 + 6.0)) * aspect, 0.03 + 0.2 * hash11(e * 6.7 + 7.0));
  vec2 q = p - start - dir * (0.35 + 0.25 * hash11(e * 8.3 + 8.0)) * s;
  float along = -dot(q, dir);
  float tail = 0.2 * min(1.0, s * 4.0);
  float across = q.x * dir.y - q.y * dir.x;
  float f = along < 0.0 ? exp(-along * along / (px * px)) : max(0.0, 1.0 - along / tail);
  return f * exp(-across * across / (px * px * 0.35)) * min(1.0, s * 6.0) * min(1.0, (1.0 - s) * 4.0);
}

// Constellations.
const vec3 FIGURES[19] = vec3[19](
  vec3(0.06, 0.0, 0.122), vec3(0.06, 0.068, 0.081), vec3(0.06, 0.122, 0.088), vec3(0.06, 0.177, 0.102),
  vec3(0.06, 0.19, 0.156), vec3(0.06, 0.272, 0.163), vec3(0.06, 0.279, 0.081),
  vec3(0.74, 0.0, 0.03), vec3(0.74, 0.05, 0.1), vec3(0.74, 0.1, 0.05), vec3(0.74, 0.15, 0.11), vec3(0.74, 0.2, 0.04),
  vec3(0.44, 0.0, 0.3), vec3(0.44, 0.12, 0.31), vec3(0.44, 0.04, 0.4), vec3(0.44, 0.064, 0.392),
  vec3(0.44, 0.088, 0.384), vec3(0.44, 0.02, 0.5), vec3(0.44, 0.136, 0.49));

bool inFigure(vec2 cell, vec2 grid, float aspect) {
  for (int i = 0; i < 19; i++) {
    vec3 s = FIGURES[i];
    if (floor(vec2((s.x + s.y / aspect) * grid.x, s.z * grid.y)) == cell) return true;
  }
  return false;
}

vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  vec2 uv = (cell + 0.5) / grid;
  float aspect = grid.x / grid.y * CELL_ASPECT;
  float px = 1.0 / grid.y;
  vec2 p = vec2(uv.x * aspect, uv.y);
  float top = treeTop(cell.x, uv.x);
  float a, edge;
  if (uv.y < top) {
    vec3 light = aurora(p, t, px, aspect, 0.0, a, edge);
    back = sky(uv.y) + light * 0.6;
    float m = meteor(p, t, aspect, px);
    if (m > 0.12) {
      ramp = 1;
      back += vec3(0.6, 0.75, 1.0) * m * 0.4;
      return vec4(0.92, 0.96, 1.0, m);
    }
    float h = hash21(cell);
    if (a < 0.6 && inFigure(cell, grid, aspect)) {
      ramp = 1;
      back += 0.06;
      return vec4(1.0, 0.98, 0.92, 0.92 + 0.08 * sin(t * 0.7 + h * 40.0));
    }
    if (h > 0.985 && a < 0.25) {
      ramp = 1;
      float twinkle = 0.3 * sin(t * (0.6 + fract(h * 91.0) * 1.8) + h * 300.0);
      return vec4(0.85, 0.9, 1.0, 0.4 + twinkle + (fract(h * 53.0) > 0.85 ? 0.3 : 0.0));
    }
    if (a + 0.12 * (h - 0.5) > 0.1) {
      ramp = 0;
      vec3 col = light / max(a, 1e-3);
      col = mix(col, vec3(1.0), smoothstep(0.8, 2.0, a) * 0.6) * min(1.2, 0.35 + a);
      return vec4(col, (a - 0.7 * edge) * (0.7 + 0.5 * h) + 0.2 * edge);
    }
    return vec4(0.0);
  }
  if (uv.y < HORIZON + 0.006) {
    ramp = 2;
    back = vec3(0.006, 0.012, 0.022);
    float h = hash21(cell + 3.0);
    float dx = 1.0 / grid.x;
    bool peak = top < treeTop(cell.x - 1.0, uv.x - dx) && top < treeTop(cell.x + 1.0, uv.x + dx);
    if (peak && (uv.y - top) * grid.y < 1.0) return vec4(0.08, 0.12, 0.15, 0.75);
    return h < 0.4 ? vec4(0.0) : vec4(0.06, 0.09, 0.115, h > 0.8 ? 0.95 : 0.55);
  }
  float depth = (uv.y - HORIZON) / (1.0 - HORIZON);
  float z = 1.0 / (0.06 + depth);
  float across = (p.x - 0.5 * aspect) * z;
  float swell = noise(vec2(across * 1.2 + t * 0.12, z * 5.0 + t * 0.35));
  float sway = (0.006 * sin(cell.y * 0.9 + t * 1.1) + 0.004 * sin(cell.y * 0.37 - t * 0.6 + p.x * 3.0)
    + 0.012 * (swell - 0.5)) * (0.4 + depth);
  vec3 water = mix(vec3(0.04, 0.08, 0.15), vec3(0.015, 0.035, 0.075), depth) * (0.7 + 0.6 * swell);
  float mirrorY = HORIZON - (uv.y - HORIZON) * 1.15;
  if (mirrorY > treeTop(floor(cell.x + sway * grid.y / CELL_ASPECT), uv.x + sway / aspect)) {
    ramp = 3;
    back = water * 0.45;
    return vec4(0.0);
  }
  vec2 mirror = vec2(p.x + sway, mirrorY);
  vec3 light = aurora(mirror, t, px, aspect, 1.5, a, edge);
  float fall = (1.0 - 0.45 * depth) * (0.55 + 0.45 * noise(vec2(cell.x * 0.6, cell.y * 0.08 - t * 0.5)));
  float m = meteor(mirror, t, aspect, px * 1.5) * fall;
  back = water + light * 0.45 * fall + vec3(0.6, 0.75, 1.0) * m * 0.3;
  float ice = smoothstep(0.53, 0.56, fbm(vec2(across * 1.8 + t * 0.015, z * 3.5 + 0.05 * sin(t * 0.5 + across * 2.0))));
  if (ice > 0.0) {
    ramp = 3;
    back = mix(back, mix(vec3(0.2, 0.29, 0.43), vec3(0.3, 0.42, 0.6), depth) + light * 0.08, ice * 0.5);
    return vec4(mix(back, vec3(0.55, 0.68, 0.85), 0.6) + light * 0.1, ice * (0.25 + 0.35 * hash21(cell + 7.0)));
  }
  float r = (a - 0.6 * edge) * fall * 0.7;
  if (r + 0.12 * (hash21(cell) - 0.5) > 0.15) { ramp = 0; return vec4(light / max(a, 1e-3) * 0.9, r); }
  if (m > 0.05) { ramp = 1; return vec4(0.8, 0.88, 1.0, m * 0.6); }
  if (swell > 0.64) { ramp = 3; return vec4(water * 2.5 + 0.05, 0.15 + 1.2 * (swell - 0.64)); }
  return vec4(0.0);
}
`,
}
