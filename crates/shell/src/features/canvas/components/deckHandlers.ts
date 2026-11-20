import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { flipDeck, setSlideMarks, setSlideNotes } from '@/features/canvas/lib/canvasDeck'

import type { CardHandlers } from '@/features/canvas/components/CanvasCard'

interface DeckChanges {
  doc: { readonly current: CanvasDoc }
  change: (doc: CanvasDoc) => void
  fit: (grow: (doc: CanvasDoc) => CanvasDoc) => void
  stopEditing: () => void
}

/** A deck card's handlers: flipping, and editing a slide's notes and highlights. */
export const deckHandlers = ({ doc, change, fit, stopEditing }: DeckChanges): Pick<CardHandlers, 'flip' | 'notes' | 'marks'> => {
  const slideOf = (id: string, slide: number) => doc.current.cards.find((c) => c.id === id)?.deck?.slides[slide]
  return {
    flip(id, at) {
      fit((d) => flipDeck(d, id, at))
    },
    notes(id, slide, edit) {
      stopEditing()
      change(setSlideNotes(doc.current, id, slide, edit(slideOf(id, slide)?.notes ?? '')))
    },
    marks(id, slide, edit) {
      change(setSlideMarks(doc.current, id, slide, edit(slideOf(id, slide)?.marks ?? [])))
    },
  }
}
