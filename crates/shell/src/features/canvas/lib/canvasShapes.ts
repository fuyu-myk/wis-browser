// Note shapes. Ellipses and pills are rounded boxes; the others draw an SVG
// outline in the note's own pixels behind its text. The text sits in a block
// inset for the shape (`.canvas-shape-text` in canvas.css), and the note grows
// taller when that block needs it.

export const NOTE_SHAPES = ['ellipse', 'diamond', 'sticky', 'pill', 'parallelogram', 'cylinder'] as const
export type NoteShape = (typeof NOTE_SHAPES)[number]

export const isNoteShape = (value: unknown): value is NoteShape =>
  typeof value === 'string' && (NOTE_SHAPES as readonly string[]).includes(value)

/** A note's size when it first takes a shape. */
export const SHAPE_SIZE: Readonly<Record<NoteShape, { w: number; h: number }>> = {
  ellipse: { w: 220, h: 140 },
  diamond: { w: 200, h: 200 },
  sticky: { w: 200, h: 200 },
  pill: { w: 220, h: 64 },
  parallelogram: { w: 240, h: 110 },
  cylinder: { w: 200, h: 150 },
}

/** Whether a shape draws an outline. */
export const isDrawn = (shape: NoteShape): boolean => shape !== 'ellipse' && shape !== 'pill'

/** How far a parallelogram leans. */
export const SLANT = 24
/** How far a cylinder's cap reaches. */
export const CAP = 10
/** How far a sticky note folds. */
export const FOLD = 18

/** How tall a shape must be for a text block this tall to sit inside it. */
export function shapeHeight(shape: NoteShape, textHeight: number, base: number): number {
  const need =
    shape === 'diamond' ? 2 * textHeight + 8 : shape === 'ellipse' ? Math.ceil(1.42 * textHeight) + 8 : textHeight
  return Math.max(base, Math.ceil(need))
}

/** A drawn shape's outline; null for the rounded boxes. */
export function outline(shape: NoteShape, w: number, h: number): { body: string; detail?: string } | null {
  const r = w - 1
  const b = h - 1
  switch (shape) {
    case 'diamond':
      return { body: `M${w / 2} 1L${r} ${h / 2}L${w / 2} ${b}L1 ${h / 2}Z` }
    case 'parallelogram':
      return { body: `M${SLANT + 1} 1L${r} 1L${r - SLANT} ${b}L1 ${b}Z` }
    case 'sticky':
      return {
        body: `M1 1H${r}V${h - FOLD}L${w - FOLD} ${b}H1Z`,
        detail: `M${w - FOLD} ${h - FOLD}H${r}L${w - FOLD} ${b}Z`,
      }
    case 'cylinder': {
      const rx = w / 2 - 1
      return {
        body: `M1 ${CAP + 1}A${rx} ${CAP} 0 0 1 ${r} ${CAP + 1}V${b - CAP}A${rx} ${CAP} 0 0 1 1 ${b - CAP}Z`,
        detail: `M1 ${CAP + 1}A${rx} ${CAP} 0 0 0 ${r} ${CAP + 1}`,
      }
    }
    default:
      return null
  }
}

/** How far a note's left and right sides lean, which moves arrows' side anchors in by half. */
export function slantOf(card: { shape?: NoteShape }): number {
  return card.shape === 'parallelogram' ? SLANT : 0
}
