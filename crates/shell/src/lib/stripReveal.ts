export interface Reveal {
  shown: boolean
  left: boolean
}

/**
 * - `rest`: the pointer rested on the top row.
 * - `focus`: keyboard focus entered the strip.
 * - `dismiss`: Esc, a press outside the bar, focus or the window going elsewhere.
 * - `release`: what held the strip open let go.
 */
export type RevealEvent = 'rest' | 'focus' | 'enter' | 'leave' | 'dismiss' | 'release'

export const HIDDEN: Reveal = { shown: false, left: false }

/** `held`: a menu, rename or drag of the strip is still going on. */
export function nextReveal(reveal: Reveal, event: RevealEvent, held: boolean): Reveal {
  switch (event) {
    case 'rest':
    case 'focus':
      return { shown: true, left: false }
    case 'enter':
      return reveal.left ? { shown: reveal.shown, left: false } : reveal
    case 'leave':
      if (!held) return HIDDEN
      return reveal.shown ? { shown: true, left: true } : reveal
    case 'dismiss':
      return held ? reveal : HIDDEN
    case 'release':
      return reveal.left && !held ? HIDDEN : reveal
  }
}
