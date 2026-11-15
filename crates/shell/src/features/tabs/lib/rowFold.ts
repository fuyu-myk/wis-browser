/** A closing sidebar row folds shut in one motion. */

import { motionOff, motionStill } from '@/lib/motion'

export const ROW_FOLD_ID = 'wis-row-fold'
export const ROW_FOLD_MS = 200
/** --ease-standard, the active-tab bar's glide. */
const FOLD_EASE = 'cubic-bezier(0.2, 0.7, 0.3, 1)'

export interface RowBox {
  height: number
  paddingTop: number
  paddingBottom: number
  /** The list's gap after the row. */
  gap: number
}

/** 'fold' moves the rows below; 'fade' keeps the row's space until it goes. */
export type FoldKind = 'fold' | 'fade'

type ReadStyle = (
  el: Element,
) => Pick<CSSStyleDeclaration, 'height' | 'paddingTop' | 'paddingBottom' | 'rowGap'>

const px = (n: number): string => `${n}px`

const FADE: Keyframe[] = [{ opacity: 1 }, { opacity: 0 }]

export function foldFrames(box: RowBox): Keyframe[] {
  return [
    {
      height: px(box.height),
      minHeight: '0px',
      paddingTop: px(box.paddingTop),
      paddingBottom: px(box.paddingBottom),
      marginBottom: '0px',
      opacity: 1,
    },
    { opacity: 0, offset: 0.6 },
    {
      height: '0px',
      minHeight: '0px',
      paddingTop: '0px',
      paddingBottom: '0px',
      marginBottom: px(-box.gap),
      opacity: 0,
    },
  ]
}

/** The space a folding row still takes up. */
export function foldRemaining(height: number, marginBottom: number, gap: number): number {
  return Math.max(0, height + gap + marginBottom)
}

/** How far a row at `top` will still rise once the folds above it finish. */
export function riseAhead(
  top: number,
  folds: readonly { top: number; remaining: number }[],
): number {
  return folds.reduce((sum, f) => (f.top < top ? sum + f.remaining : sum), 0)
}

function rowBox(el: HTMLElement, read: ReadStyle): RowBox {
  const style = read(el)
  const list = el.parentElement
  return {
    height: parseFloat(style.height) || 0,
    paddingTop: parseFloat(style.paddingTop) || 0,
    paddingBottom: parseFloat(style.paddingBottom) || 0,
    gap: list ? parseFloat(read(list).rowGap) || 0 : 0,
  }
}

/** Reduced fades the row in place; Off folds it at once. Null when already folding. */
export function foldRow(el: HTMLElement, read: ReadStyle = getComputedStyle): FoldKind | null {
  if (el.getAnimations().some((a) => a.id === ROW_FOLD_ID)) return null
  const off = motionOff()
  const kind: FoldKind = motionStill() && !off ? 'fade' : 'fold'
  const anim = el.animate(kind === 'fade' ? FADE : foldFrames(rowBox(el, read)), {
    duration: off ? 0 : ROW_FOLD_MS,
    easing: FOLD_EASE,
    fill: 'forwards',
  })
  anim.id = ROW_FOLD_ID
  return kind
}
