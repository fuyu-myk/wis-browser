import { useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type RefObject } from 'react'

import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import type { CanvasCommands } from '@/features/canvas/lib/canvasMenu'
import { imageSrc } from '@/features/canvas/lib/canvasImages'
import { pageCard } from '@/features/canvas/lib/deckPage'

import { follow, transformOf } from '@/features/canvas/components/dom'

const PULL_SLOP = 4

/** Keeps the click that ends a pull on a thumbnail from flipping the deck to it. */
function swallowClick() {
  const swallow = (e: Event) => e.stopPropagation()
  window.addEventListener('click', swallow, true)
  setTimeout(() => window.removeEventListener('click', swallow, true))
}

/**
 * Pulls a page out of a deck's slide list: the card it would make follows the
 * pointer, and letting go on the canvas, off the deck, places it there.
 */
export function usePagePull(
  viewport: RefObject<HTMLElement | null>,
  doc: { readonly current: CanvasDoc },
  canvasPoint: (clientX: number, clientY: number) => { x: number; y: number },
  extract: CanvasCommands['extractPage'],
) {
  const [ghost, setGhost] = useState<CanvasCard | null>(null)
  const ghostRef = useRef<HTMLDivElement>(null)
  const place = useRef({ transform: '', visibility: 'hidden' })
  const show = () => {
    if (ghostRef.current) Object.assign(ghostRef.current.style, place.current)
  }
  useLayoutEffect(show, [ghost])
  const start = (deckId: string, slide: number, e: ReactPointerEvent<HTMLElement>, onClick: () => void) => {
    const from = { x: e.clientX, y: e.clientY }
    let made: CanvasCard | null = null
    const lands = (x: number, y: number) => {
      const over = document.elementFromPoint(x, y)
      return !!over && !!viewport.current?.contains(over) && over.closest<HTMLElement>('[data-card]')?.dataset.card !== deckId
    }
    follow(
      (ev) => {
        if (!made && Math.hypot(ev.clientX - from.x, ev.clientY - from.y) < PULL_SLOP) return
        const at = canvasPoint(ev.clientX, ev.clientY)
        if (!made) {
          made = pageCard(doc.current, deckId, { slide, at }, [], () => 'ghost')
          setGhost(made)
        }
        if (!made) return
        place.current = {
          transform: transformOf(at.x - made.w / 2, at.y - (made.h ?? 0) / 2),
          visibility: lands(ev.clientX, ev.clientY) ? 'visible' : 'hidden',
        }
        show()
      },
      (ev) => {
        if (!made) return onClick()
        setGhost(null)
        swallowClick()
        if (ev.type === 'pointerup' && lands(ev.clientX, ev.clientY)) {
          extract(deckId, { slide, at: canvasPoint(ev.clientX, ev.clientY) })
        }
      },
    )
  }
  return { start, ghost, ghostRef }
}

export function PageGhost({ card, ghostRef }: { card: CanvasCard; ghostRef: RefObject<HTMLDivElement> }) {
  if (!card.image) return null
  return (
    <div
      ref={ghostRef}
      className="canvas-card is-image canvas-ghost"
      aria-hidden
      style={{ width: card.w, height: card.h }}
    >
      <figure className="canvas-captioned">
        <img className="canvas-image" src={imageSrc(card.image, false)} alt="" draggable={false} />
        <figcaption className="canvas-caption">{card.text}</figcaption>
      </figure>
    </div>
  )
}
