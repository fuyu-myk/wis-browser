/** Find inside a table card: the cells whose shown text holds a query, sheet by sheet, rows in the card's order. */

import { fold } from '@/features/canvas/lib/canvasFind'
import { cellText, MAX_COLUMNS, type CardTable, type TableSheet } from '@/features/canvas/lib/canvasTable'
import { rowOrder } from '@/features/canvas/lib/tableQuery'

export const MAX_FOUND = 10_000

/** A cell by sheet, index in `sheet.rows` and column. */
export interface CellAt {
  sheet: number
  row: number
  column: number
}

/** The matches inside the card searched. */
export interface CellFinds {
  cells: readonly CellAt[]
  current: CellAt | null
  seq: number
}

export interface TableFinds {
  cells: CellAt[]
  hidden: number
  /** Whether more matched than `MAX_FOUND`. */
  more: boolean
}

interface SheetText {
  rows: string[]
  order: number[] | null
}

export type FindCache = WeakMap<TableSheet, SheetText>

const BETWEEN = '\u0000'

export const findCache = (): FindCache => new WeakMap()

/** A number naming a cell of a sheet. */
export const cellKey = (row: number, column: number): number => row * MAX_COLUMNS + column

function textOf(sheet: TableSheet, cache: FindCache): SheetText {
  let text = cache.get(sheet)
  if (!text) {
    const rows = sheet.rows.map((row) => fold(row.map((c) => cellText(c ?? null)).join(BETWEEN)))
    text = { rows, order: rowOrder(sheet) }
    cache.set(sheet, text)
  }
  return text
}

function shownRows(sheet: TableSheet, order: readonly number[] | null): number[] {
  const first = sheet.header ? 1 : 0
  const rows = first ? [0] : []
  if (order) rows.push(...order)
  else for (let i = first; i < sheet.rows.length; i++) rows.push(i)
  return rows
}

function columnsOf(row: string, q: string): number[] {
  if (!row.includes(q)) return []
  return row.split(BETWEEN).flatMap((cell, column) => (cell.includes(q) ? [column] : []))
}

export function findInTable(table: CardTable, query: string, cache: FindCache): TableFinds {
  const found: TableFinds = { cells: [], hidden: 0, more: false }
  const q = fold(query).split(BETWEEN).join('')
  if (q.trim() === '') return found
  table.sheets.forEach((sheet, at) => {
    const { rows, order } = textOf(sheet, cache)
    const shown = shownRows(sheet, order)
    for (const row of shown) {
      for (const column of columnsOf(rows[row], q)) {
        if (found.cells.length < MAX_FOUND) found.cells.push({ sheet: at, row, column })
        else found.more = true
      }
    }
    if (!sheet.filters?.length) return
    const kept = new Set(shown)
    rows.forEach((row, i) => {
      if (!kept.has(i)) found.hidden += columnsOf(row, q).length
    })
  })
  return found
}

/** The first match on the sheet shown or a later one, else the first. */
export function startAt(cells: readonly CellAt[], shown: number): number {
  const at = cells.findIndex((c) => c.sheet >= shown)
  return at < 0 ? 0 : at
}
