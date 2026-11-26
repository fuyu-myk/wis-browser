/** Cells a scene's own code draws for the whole grid, of which each pane takes its part. */

import type { Field } from '@/features/scenes/lib/renderer'

/** The pane's part of the grid's RGBA cells, into `out`, which holds the pane's cells. */
export function sliceOf(buf: Uint8Array, field: Field, out: Uint8Array): Uint8Array {
  const [gw] = field.grid, [x, y] = field.origin, [w, h] = field.size
  for (let r = 0; r < h; r++) out.set(buf.subarray(((y + r) * gw + x) * 4, ((y + r) * gw + x + w) * 4), r * w * 4)
  return out
}
