import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import { flipDeck, setSlideMarks, setSlideNotes } from '@/features/canvas/lib/canvasDeck'
import { showSheet } from '@/features/canvas/lib/canvasTable'
import { filterSheet, sortSheet } from '@/features/canvas/lib/tableQuery'

import type { CardHandlers } from '@/features/canvas/components/CanvasCard'

interface DeckChanges {
  doc: { readonly current: CanvasDoc }
  change: (doc: CanvasDoc) => void
  fit: (grow: (doc: CanvasDoc) => CanvasDoc) => void
  stopEditing: () => void
}

/** Deck and table cards' handlers: flipping, editing a slide's notes and highlights, switching, sorting and filtering sheets. */
export const deckHandlers = ({
  doc,
  change,
  fit,
  stopEditing,
}: DeckChanges): Pick<CardHandlers, 'flip' | 'notes' | 'marks' | 'sheet' | 'sort' | 'filter'> => {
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
    sheet(id, at) {
      fit((d) => showSheet(d, id, at))
    },
    sort(id, at, by) {
      fit((d) => sortSheet(d, id, at, by))
    },
    filter(id, at, column, rule) {
      fit((d) => filterSheet(d, id, at, column, rule))
    },
  }
}
