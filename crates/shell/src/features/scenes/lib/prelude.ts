/** GLSL every scene can call: hashes, value noise, fractal noise and the light of the scene's sun. */
export const PRELUDE = `
float hash11(float p) { p = fract(p * 0.1031); p *= p + 33.33; p *= p + p; return fract(p); }
float hash21(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash21(i), hash21(i + vec2(1, 0)), u.x), mix(hash21(i + vec2(0, 1)), hash21(i + vec2(1, 1)), u.x), u.y);
}
float fbm(vec2 p) {
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
  return v;
}
// 0 at night (sun 12 degrees or more below the horizon), 1 in full daylight (sun 10 degrees up or more).
float daylight() { return smoothstep(-0.21, 0.17, uSun.x); }
// Peaks as the sun crosses the horizon, fading by about 8 degrees either side.
float golden() { return exp(-uSun.x * uSun.x / 0.012); }
`
