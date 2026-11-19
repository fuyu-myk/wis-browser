/**
 * Opens PDF, PowerPoint and Word files dropped, pasted or picked onto the canvas as
 * deck cards: Rust draws the pages, then each deck lands where the file was dropped, selected,
 * as one undo step.
 */

import { useCallback, useRef, type MutableRefObject } from 'react'

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import type { CanvasChannel } from '@/features/canvas/lib/canvasChannel'
import { deckCard, deckFromReply, deckKind, deckName, deckUnit, isDeckFile } from '@/features/canvas/lib/canvasDeck'
import { addCards } from '@/features/canvas/lib/canvasImages'
import { useFlash } from '@/features/canvas/hooks/useFlash'

import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'
import { readBase64 } from '@/features/canvas/components/dom'

/** Mirrors Rust's `deck::MAX_BYTES`. */
const MAX_DECK_BYTES = 40 * 1024 * 1024
const MAX_DECKS = 3
const STAGGER = 40

const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Wis could not open that file.')

export function useCanvasDecks(
  channel: CanvasChannel,
  openId: MutableRefObject<string | null>,
  docRef: MutableRefObject<CanvasDoc | null>,
  onChange: (doc: CanvasDoc) => void,
  surface: MutableRefObject<SurfaceHandle | null>,
  setNotice: (update: (shown: string | null) => string | null) => void,
): (files: readonly File[], at: { x: number; y: number }) => void {
  const queue = useRef<Promise<void>>(Promise.resolve())
  const flash = useFlash(setNotice)

  return useCallback(
    (files, at) => {
      const canvas = openId.current
      const all = files.filter(isDeckFile)
      const decks = all.slice(0, MAX_DECKS)
      const open = async (file: File, i: number) => {
        const name = deckName(file.name)
        if (file.size > MAX_DECK_BYTES) throw new Error(`${name} is over 40 MB, too large to open on a canvas.`)
        const opening = `Opening ${name}…`
        setNotice(() => opening)
        const kind = deckKind(file) ?? 'pdf'
        const { deck, stopped } = deckFromReply(await channel.openDeck(kind, await readBase64(file)))
        const doc = docRef.current
        if (openId.current !== canvas || !doc) {
          setNotice((shown) => (shown === opening ? null : shown))
          return
        }
        const card = deckCard(crypto.randomUUID(), { x: at.x + i * STAGGER, y: at.y + i * STAGGER }, name, { ...deck, kind })
        onChange(addCards(doc, [card]))
        surface.current?.select([card.id])
        const kept = deck.slides.length
        const unit = deckUnit({ kind })
        if (stopped) flash(`Opened ${kept} ${kept === 1 ? unit : `${unit}s`} of ${name}. ${stopped}`)
        else flash(deck.total ? `Opened the first ${kept} of ${deck.total} ${unit}s of ${name}.` : `Opened ${name}.`)
      }
      const run = async () => {
        for (const [i, file] of decks.entries()) {
          await open(file, i).catch((error: unknown) => flash(messageOf(error)))
        }
        if (all.length > MAX_DECKS) flash(`Opened the first ${MAX_DECKS} files; drop the rest again.`)
      }
      queue.current = queue.current.then(run, run)
    },
    [channel, openId, docRef, onChange, surface, setNotice, flash],
  )
}
