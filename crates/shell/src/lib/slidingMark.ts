/**
 * The rounded-square highlight behind the selected item of an icon strip.
 * It slides when the selection moves, fades in and out where it stands,
 * and follows layout changes at once.
 */

export interface MarkBox {
  x: number
  y: number
  width: number
  height: number
}

export interface Mark {
  box: MarkBox | null
  shown: boolean
  glide: boolean
}

export const NO_MARK: Mark = { box: null, shown: false, glide: false }

const same = (a: MarkBox, b: MarkBox): boolean =>
  a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height

/** The mark for the selected item's `box`, or `null` when nothing is selected. */
export function nextMark(prev: Mark, box: MarkBox | null, selectionMoved: boolean): Mark {
  if (box === null) {
    return prev.shown ? { box: prev.box, shown: false, glide: false } : prev
  }
  if (!prev.shown || prev.box === null) return { box, shown: true, glide: false }
  if (same(prev.box, box)) return prev
  return { box, shown: true, glide: selectionMoved }
}
