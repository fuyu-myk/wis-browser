import { createContext, useCallback, useEffect, useMemo, useRef, useState, type MutableRefObject } from 'react'
import { flushSync } from 'react-dom'

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { flipDeck, shownSlide } from '@/features/canvas/lib/canvasDeck'
import { showKey, soleDeck, type ShowPlace } from '@/features/canvas/lib/deckShow'

import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'
import { typing } from '@/features/canvas/components/dom'

export interface PresentOptions {
  start?: boolean
  full?: boolean
}

/** What a deck card's play button and its menu reach. */
export interface Presenter {
  present: (id: string, options?: PresentOptions) => void
  menu: (id: string, at: { x: number; y: number }) => void
}

export const DeckPresenter = createContext<Presenter | null>(null)

const REOPEN_MS = 400

export interface Showing extends ShowPlace {
  id: string
  full: boolean
}

export interface DeckShowState {
  showing: Showing | null
  menu: { id: string; x: number; y: number } | null
  presenter: Presenter
  move: (place: ShowPlace) => void
  leave: () => void
  closeMenu: () => void
}

/**
 * The deck being presented, the play button's menu, and F, which presents the one deck selected
 * straight to full screen.
 */
export function useDeckShow(
  docRef: MutableRefObject<CanvasDoc | null>,
  surface: MutableRefObject<SurfaceHandle | null>,
  onFit: (grow: (doc: CanvasDoc) => CanvasDoc) => void,
): DeckShowState {
  const [showing, setShowing] = useState<Showing | null>(null)
  const [menu, setMenu] = useState<DeckShowState['menu']>(null)
  const closed = useRef({ id: '', at: 0 })

  const presenter = useMemo<Presenter>(
    () => ({
      present(id, { start = false, full = false } = {}) {
        const deck = docRef.current?.cards.find((c) => c.id === id)?.deck
        if (!deck || deck.slides.length === 0) return
        flushSync(() => {
          setMenu(null)
          setShowing({ id, at: start ? 0 : shownSlide(deck), step: 0, full })
        })
      },
      menu(id, at) {
        if (closed.current.id === id && performance.now() - closed.current.at < REOPEN_MS) return
        setMenu({ id, ...at })
      },
    }),
    [docRef],
  )

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (showKey(e) !== 'full' || e.repeat || e.defaultPrevented || typing(e.target)) return
      const doc = docRef.current
      const id = doc && soleDeck(doc, surface.current?.selection() ?? [])
      if (!id) return
      e.preventDefault()
      presenter.present(id, { full: true })
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [docRef, surface, presenter])

  const move = useCallback((place: ShowPlace) => setShowing((s) => s && { ...s, ...place }), [])
  const leave = useCallback(() => {
    if (showing) onFit((doc) => flipDeck(doc, showing.id, showing.at))
    setShowing(null)
  }, [showing, onFit])
  const closeMenu = useCallback(() => {
    if (menu) closed.current = { id: menu.id, at: performance.now() }
    setMenu(null)
  }, [menu])

  return { showing, menu, presenter, move, leave, closeMenu }
}
