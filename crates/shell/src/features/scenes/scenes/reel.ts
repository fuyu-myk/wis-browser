import type { ReelScene } from '@/bindings/types'
import { createReel, reelGlyphs } from '@/features/scenes/lib/reel'
import type { SceneSource } from '@/features/scenes/lib/renderer'

/** 
 * A drop-in text reel as a scene: the cells its prepare draws, in the reel's colour (uMat's first column) over its
 * background (the second).
 */
export function reelSource(reel: ReelScene): SceneSource {
  const glyphs = reelGlyphs(reel.frames)
  return {
    ramps: glyphs.ramps,
    prepare: () => createReel(reel, glyphs),
    glsl: `
vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {
  back = uMat[1];
  vec4 s = texelFetch(uCells, ivec2(cell - uOrigin), 0);
  if (s.a < 0.5) return vec4(0.0);
  ramp = int(s.r * 255.0 + 0.5);
  return vec4(uMat[0], s.g);
}
`,
  }
}
