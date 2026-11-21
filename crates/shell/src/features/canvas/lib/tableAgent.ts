/**
 * A table card as the canvas agent sees it: each sheet's size, columns and header, and its rows
 * read in parts, keyed by the row numbers the card shows. The cells cannot change.
 */

import { fail, finite, readRoom, type Room } from '@/features/canvas/lib/agentTool'
import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import type { ToolOutcome } from '@/features/canvas/lib/canvasAgent'
import {
  columnName,
  sheetName,
  shownSheet,
  type CardTable,
  type TableCell,
  type TableSheet,
} from '@/features/canvas/lib/canvasTable'

/** A selected table's rows in the request. */
const CONTEXT_ROWS = 2_000
/** A selected table's header in the request. */
const CONTEXT_HEADER = 600
const HEADER_CHARS = 2_000
/** The least of a long cell a cut row keeps. */
const MIN_CUT = 20

type Rows = Record<number, TableCell[]>

interface RowsRead {
  rows: Rows
  next_row?: number
}

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const tableOf = (card: CanvasCard): CardTable => card.table ?? fail(`card ${card.id} is not a table`)
const named = (card: CanvasCard) => card.text || 'Table'
const headerOf = (sheet: TableSheet) => (sheet.header ? 1 : 0)
/** The number the card shows beside `sheet.rows[i]`. */
const numberOf = (sheet: TableSheet, i: number) => sheet.at[0] + i + 1

function trimmed(row: readonly TableCell[]): TableCell[] {
  let end = row.length
  while (end > 0 && row[end - 1] === null) end--
  return row.slice(0, end)
}

/** `cells` with their long text cut so the row comes to about `max` characters. */
function within(cells: TableCell[], max: number): TableCell[] {
  if (JSON.stringify(cells).length <= max) return cells
  const each = Math.max(MIN_CUT, Math.floor(max / cells.length) - 8)
  return cells.map((c) => (typeof c === 'string' && c.length > each ? `${c.slice(0, each)}…` : c))
}

function columnsOf(sheet: TableSheet): string {
  const width = sheet.rows.reduce((most, row) => Math.max(most, row.length), 0)
  const first = columnName(sheet.at[1])
  return width <= 1 ? first : `${first} to ${columnName(sheet.at[1] + width - 1)}`
}

function sheetHead(sheet: TableSheet, at: number) {
  const header = headerOf(sheet)
  return {
    sheet: at + 1,
    name: sheetName(sheet, at),
    row_count: sheet.rows.length - header,
    ...(sheet.size[0] > sheet.rows.length ? { file_row_count: sheet.size[0] - header } : {}),
    columns: columnsOf(sheet),
    ...(header ? { header: within(trimmed(sheet.rows[0]), HEADER_CHARS) } : {}),
  }
}

/**
 * `sheet.rows[from]` to `sheet.rows[to]` without the empty ones, as many as `room` holds;
 * `next_row` is where a cut stopped. `oneAtLeast` takes the first row whatever its size.
 */
function rowsOf(sheet: TableSheet, from: number, to: number, room: Room, oneAtLeast: boolean): RowsRead {
  const rows: Rows = {}
  let kept = 0
  for (let i = from; i <= to; i++) {
    const whole = trimmed(sheet.rows[i])
    if (whole.length === 0) continue
    const n = numberOf(sheet, i)
    const size = String(n).length + JSON.stringify(whole).length + 4
    if (size > room.left && (kept > 0 || !oneAtLeast)) return { rows, next_row: n }
    const cells = size > room.left ? within(whole, room.left - String(n).length - 4) : whole
    room.left = Math.max(0, room.left - size)
    rows[n] = cells
    kept++
  }
  return { rows }
}

/** What read_cards gives for a table, from the room the whole read shares. */
export function tableRead(card: CanvasCard, room: Room) {
  const table = tableOf(card)
  return {
    id: card.id,
    kind: 'table',
    text: card.text,
    shown: shownSheet(table) + 1,
    sheets: table.sheets.map((sheet, at) => {
      const head = sheetHead(sheet, at)
      room.left = Math.max(0, room.left - JSON.stringify(head).length)
      return { ...head, ...rowsOf(sheet, headerOf(sheet), sheet.rows.length - 1, room, false) }
    }),
  }
}

const tableCard = (doc: CanvasDoc, id: unknown): CanvasCard => {
  const card = typeof id === 'string' ? doc.cards.find((c) => c.id === id) : undefined
  if (!card) return fail(`there is no card ${String(id)}`)
  tableOf(card)
  return card
}

function sheetAt(table: CardTable, n: unknown): number {
  if (n === undefined) return shownSheet(table)
  const count = table.sheets.length
  if (!finite(n) || !Number.isInteger(n) || n < 1 || n > count)
    return fail(`there is no sheet ${String(n)}; sheets are numbered 1 to ${count}`)
  return n - 1
}

export function readTableRows(doc: CanvasDoc, args: Record<string, unknown>): ToolOutcome {
  const card = tableCard(doc, args.id)
  const table = tableOf(card)
  const at = sheetAt(table, args.sheet)
  const sheet = table.sheets[at]
  const where = table.sheets.length > 1 ? `“${named(card)}”, ${sheetName(sheet, at)}` : `“${named(card)}”`
  const first = headerOf(sheet)
  const last = sheet.rows.length - 1
  const head = { id: card.id, ...sheetHead(sheet, at) }
  if (last < first) return { doc, result: JSON.stringify({ ...head, rows: {} }), summary: `Read ${where}`, details: [] }
  const index = (n: unknown, fallback: number) =>
    finite(n) ? clamp(Math.round(n) - sheet.at[0] - 1, first, last) : fallback
  const from = index(args.from, first)
  const to = Math.max(from, index(args.to, last))
  const room = readRoom()
  room.left -= JSON.stringify(head).length
  const read = rowsOf(sheet, from, to, room, true)
  const start = numberOf(sheet, from)
  const end = read.next_row === undefined ? numberOf(sheet, to) : read.next_row - 1
  const which = end === start ? `row ${start}` : `rows ${start} to ${end}`
  return { doc, result: JSON.stringify({ ...head, ...read }), summary: `Read ${which} of ${where}`, details: [] }
}

const cut = (text: string, max: number) => (text.length <= max ? text : `${text.slice(0, max)}…`)

/** A selected table in the request: its name, the sheet shown, and that sheet's header and first rows. */
export function tableContext(card: CanvasCard): string {
  const table = tableOf(card)
  const at = shownSheet(table)
  const sheet = table.sheets[at]
  const head = sheetHead(sheet, at)
  const read = rowsOf(sheet, headerOf(sheet), sheet.rows.length - 1, { left: CONTEXT_ROWS }, false)
  const lines = Object.entries(read.rows).map(([n, cells]) => `${n}: ${JSON.stringify(cells)}`)
  const rows = head.row_count === 1 ? 'row' : 'rows'
  const said = [
    card.text,
    `Shown: sheet ${at + 1} of ${table.sheets.length}, “${head.name}”, ${head.row_count} ${rows}, columns ${head.columns}.`,
  ]
  if (head.header) said.push(`Its header: ${cut(JSON.stringify(head.header), CONTEXT_HEADER)}`)
  if (lines.length > 0) said.push(`Its rows, by number:\n${lines.join('\n')}`)
  if (read.next_row !== undefined) said.push(`More from row ${read.next_row}; read_rows has them.`)
  else if (lines.length === 0) said.push('It has no rows.')
  return said.join('\n')
}
