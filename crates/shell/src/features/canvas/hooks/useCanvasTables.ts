/**
 * Opens spreadsheets and separated text files dropped, pasted or picked onto the canvas as table
 * cards: Rust reads the cells, then each table lands where the file was dropped, selected, as one
 * undo step. A long separated text file sends only its start.
 */

import { useCallback, useRef, type MutableRefObject } from 'react'

import type { CanvasDoc } from '@/features/canvas/lib/canvas'
import type { CanvasChannel } from '@/features/canvas/lib/canvasChannel'
import { addCards } from '@/features/canvas/lib/canvasImages'
import {
  columnWidths,
  CSV_SLICE,
  hasRoom,
  isTableFile,
  looksLikeHeader,
  MAX_TABLE_FILE,
  openedNotice,
  tableCard,
  tableFromReply,
  tableKind,
  tableName,
  type CardTable,
  type TableKind,
} from '@/features/canvas/lib/canvasTable'
import { useFlash } from '@/features/canvas/hooks/useFlash'

import type { SurfaceHandle } from '@/features/canvas/components/CanvasSurface'
import { readBase64 } from '@/features/canvas/components/dom'

const MAX_TABLES = 3
const STAGGER = 40
const CELL_FONT = '12px'
const NO_ROOM = 'This canvas has no room for that table. Try it on a new canvas.'

const messageOf = (error: unknown) => (error instanceof Error ? error.message : 'Wis could not open that file.')

/** Widths of text in the table's cell font, bold for a header; a guess when there is no canvas. */
function measurer(): (text: string, bold: boolean) => number {
  const context = document.createElement('canvas').getContext('2d')
  if (!context) return (text) => text.length * 7
  const family = getComputedStyle(document.documentElement).getPropertyValue('--font-sans').trim() || 'sans-serif'
  const fonts = [`400 ${CELL_FONT} ${family}`, `600 ${CELL_FONT} ${family}`]
  let set = ''
  return (text, bold) => {
    const font = fonts[bold ? 1 : 0]
    if (font !== set) context.font = set = font
    return context.measureText(text).width
  }
}

/** The table as its card keeps it: each sheet's header guessed and its columns measured. */
function laidOut(table: CardTable, kind: TableKind): CardTable {
  const measure = measurer()
  const sheets = table.sheets.map((sheet) => {
    const headed = looksLikeHeader(sheet.rows) ? { ...sheet, header: true as const } : sheet
    return { ...headed, widths: columnWidths(headed, measure) }
  })
  return { sheets, kind, at: 0 }
}

export function useCanvasTables(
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
      const all = files.filter(isTableFile)
      const tables = all.slice(0, MAX_TABLES)
      const open = async (file: File, i: number) => {
        const name = tableName(file.name)
        const kind = tableKind(file) ?? 'csv'
        const partial = kind === 'csv' && file.size > CSV_SLICE
        if (!partial && file.size > MAX_TABLE_FILE) throw new Error(`${name} is over 40 MB, too large to open on a canvas.`)
        const opening = `Opening ${name}…`
        setNotice(() => opening)
        const data = await readBase64(partial ? file.slice(0, CSV_SLICE) : file)
        const { table, skipped } = tableFromReply(await channel.openTable(kind, partial, data))
        const doc = docRef.current
        if (openId.current !== canvas || !doc) {
          setNotice((shown) => (shown === opening ? null : shown))
          return
        }
        const kept = laidOut(table, kind)
        const card = tableCard(crypto.randomUUID(), { x: at.x + i * STAGGER, y: at.y + i * STAGGER }, name, kept)
        const next = addCards(doc, [card])
        if (!hasRoom(next)) throw new Error(NO_ROOM)
        onChange(next)
        surface.current?.select([card.id])
        flash(openedNotice(name, kept, skipped, partial))
      }
      const run = async () => {
        for (const [i, file] of tables.entries()) {
          await open(file, i).catch((error: unknown) => flash(messageOf(error)))
        }
        if (all.length > MAX_TABLES) flash(`Opened the first ${MAX_TABLES} files; drop the rest again.`)
      }
      queue.current = queue.current.then(run, run)
    },
    [channel, openId, docRef, onChange, surface, setNotice, flash],
  )
}
