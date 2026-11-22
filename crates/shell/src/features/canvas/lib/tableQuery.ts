/**
 * Sorting and filtering a table card's sheet. Rows are kept by their index in `sheet.rows`. A
 * sheet's sort and filters are not undo steps.
 */

import { MAX_CARD_HEIGHT, MIN_TABLE_HEIGHT, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { hasChips, shownSheet, TABLE_CHIPS } from '@/features/canvas/lib/canvasTable'
import {
  cellText,
  columnName,
  MAX_FILTER_TEXT,
  type FilterRule,
  type NumberTest,
  type TableCell,
  type TableFilter,
  type TableSheet,
  type TableSort,
} from '@/features/canvas/lib/cardTable'

export type ColumnKind = 'number' | 'text'

interface SheetQuery {
  sort?: TableSort
  filters?: readonly TableFilter[]
}

const collator = new Intl.Collator('en-GB', { numeric: true, sensitivity: 'base' })
/** How near two numbers are to count as equal, for their size. */
const NEAR = 1e-9
const PLAIN_NUMBER = /^([-+]?)[£$€¥]?(\d{1,3}(?:,\d{3})+(?:\.\d*)?|\d+\.?\d*|\.\d+)(e[-+]?\d+)?[£$€¥]?$/

const headerOf = (sheet: TableSheet) => (sheet.header ? 1 : 0)
export const cellOf = (sheet: TableSheet, row: number, column: number): TableCell => sheet.rows[row][column] ?? null
export const numberOf = (cell: TableCell): number | null =>
  typeof cell === 'number' ? cell : Array.isArray(cell) ? cell[0] : null
export const blank = (cell: TableCell): boolean => cell === null || (typeof cell === 'string' && cell.trim() === '')
const fold = (text: string) => text.trim().toLowerCase()
const near = (a: number, b: number) => Math.abs(a - b) <= NEAR * Math.max(1, Math.abs(a), Math.abs(b))

const COMPARE: Record<Exclude<NumberTest, '!='>, (a: number, b: number) => boolean> = {
  '=': near,
  '<': (a, b) => a < b && !near(a, b),
  '<=': (a, b) => a < b || near(a, b),
  '>': (a, b) => a > b && !near(a, b),
  '>=': (a, b) => a > b || near(a, b),
}
const SIGNS: Record<NumberTest, string> = { '=': '=', '!=': '≠', '<': '<', '<=': '≤', '>': '>', '>=': '≥' }
const SORTS: Record<ColumnKind, readonly [string, string]> = {
  number: ['smallest first', 'largest first'],
  text: ['A to Z', 'Z to A'],
}

function matcher(rule: FilterRule): (cell: TableCell) => boolean {
  switch (rule.test) {
    case 'contains': {
      const part = rule.text.toLowerCase()
      return (cell) => cell !== null && cellText(cell).toLowerCase().includes(part)
    }
    case 'is': {
      const whole = fold(rule.text)
      return (cell) => cell !== null && fold(cellText(cell)) === whole
    }
    case 'empty':
      return blank
    case 'filled':
      return (cell) => !blank(cell)
    case 'between': {
      const { value, to } = rule
      return (cell) => {
        const n = numberOf(cell)
        return n !== null && COMPARE['>='](n, value) && COMPARE['<='](n, to)
      }
    }
    case '!=': {
      const { value } = rule
      return (cell) => {
        const n = numberOf(cell)
        return n === null || !near(n, value)
      }
    }
    default: {
      const { value } = rule
      const test = COMPARE[rule.test]
      return (cell) => {
        const n = numberOf(cell)
        return n !== null && test(n, value)
      }
    }
  }
}

/** Numbers by value before text; equal cells keep their order. */
function compare(a: TableCell, b: TableCell): number {
  const x = numberOf(a)
  const y = numberOf(b)
  if (x !== null && y !== null) return x - y
  if (x !== null || y !== null) return x !== null ? -1 : 1
  return collator.compare(cellText(a), cellText(b))
}

/** `rows` sorted, empty cells last. */
function sorted(sheet: TableSheet, rows: readonly number[], { column, down }: TableSort): number[] {
  const way = down ? -1 : 1
  const filled = rows.filter((i) => !blank(cellOf(sheet, i, column)))
  const empty = rows.filter((i) => blank(cellOf(sheet, i, column)))
  filled.sort((i, j) => way * compare(cellOf(sheet, i, column), cellOf(sheet, j, column)))
  return [...filled, ...empty]
}

export function queryRows(sheet: TableSheet, query: SheetQuery): number[] {
  const tests = (query.filters ?? []).map((f) => ({ column: f.column, test: matcher(f) }))
  const rows: number[] = []
  for (let i = headerOf(sheet); i < sheet.rows.length; i++) {
    if (tests.every(({ column, test }) => test(cellOf(sheet, i, column)))) rows.push(i)
  }
  return query.sort ? sorted(sheet, rows, query.sort) : rows
}

export const rowOrder = (sheet: TableSheet): number[] | null =>
  sheet.sort || sheet.filters?.length ? queryRows(sheet, sheet) : null

function chipsHeight(h: number, shown: boolean, was: TableSheet, next: TableSheet): number {
  if (!shown || hasChips(was) === hasChips(next)) return h
  const grown = hasChips(next) ? h + TABLE_CHIPS : h - TABLE_CHIPS
  return Math.min(MAX_CARD_HEIGHT, Math.max(MIN_TABLE_HEIGHT, grown))
}

function requery(doc: CanvasDoc, id: string, at: number, change: (query: SheetQuery) => SheetQuery): CanvasDoc {
  const table = doc.cards.find((c) => c.id === id)?.table
  const sheet = table?.sheets[at]
  if (!table || !sheet) return doc
  const { sort, filters } = change({ sort: sheet.sort, filters: sheet.filters })
  const kept = filters?.length ? filters : undefined
  if (JSON.stringify([sort, kept]) === JSON.stringify([sheet.sort, sheet.filters])) return doc
  const { sort: _sort, filters: _filters, ...rest } = sheet
  const next: TableSheet = { ...rest, ...(sort && { sort }), ...(kept && { filters: [...kept] }) }
  const sheets = table.sheets.map((s, i) => (i === at ? next : s))
  const shown = shownSheet(table) === at
  return {
    ...doc,
    cards: doc.cards.map((c) =>
      c.id === id
        ? { ...c, ...(c.h !== undefined && { h: chipsHeight(c.h, shown, sheet, next) }), table: { ...table, sheets } }
        : c,
    ),
  }
}

export const sortSheet = (doc: CanvasDoc, id: string, at: number, sort: TableSort | null): CanvasDoc =>
  requery(doc, id, at, (query) => ({ ...query, sort: sort ?? undefined }))

export function filterSheet(doc: CanvasDoc, id: string, at: number, column: number, rule: FilterRule | null): CanvasDoc {
  return requery(doc, id, at, ({ sort, filters = [] }) => {
    if (!rule) return { sort, filters: filters.filter((f) => f.column !== column) }
    const filter: TableFilter = { ...rule, column }
    const had = filters.some((f) => f.column === column)
    return { sort, filters: had ? filters.map((f) => (f.column === column ? filter : f)) : [...filters, filter] }
  })
}

/** A column's header text, else its letter. */
export function columnLabel(sheet: TableSheet, column: number): string {
  const label = sheet.header ? cellOf(sheet, 0, column) : null
  return (label === null ? '' : cellText(label).trim()) || columnName(sheet.at[1] + column)
}

/** Whether a column holds mostly numbers or text. */
export function columnKind(sheet: TableSheet, column: number): ColumnKind {
  let numbers = 0
  let texts = 0
  for (let i = headerOf(sheet); i < sheet.rows.length; i++) {
    const cell = cellOf(sheet, i, column)
    if (numberOf(cell) !== null) numbers++
    else if (!blank(cell)) texts++
  }
  return numbers > 0 && numbers >= texts ? 'number' : 'text'
}

export const sortWords = (kind: ColumnKind, down: boolean): string => SORTS[kind][down ? 1 : 0]

export const sortLabel = (sheet: TableSheet, { column, down }: TableSort): string =>
  `${columnLabel(sheet, column)}, ${sortWords(columnKind(sheet, column), down === true)}`

export function shownNumber(sheet: TableSheet, column: number, value: number): string {
  for (let i = headerOf(sheet); i < sheet.rows.length; i++) {
    const cell = cellOf(sheet, i, column)
    if (Array.isArray(cell) && cell[0] === value) return cell[1]
  }
  return value.toLocaleString('en-GB', { maximumFractionDigits: 10 })
}

export function filterLabel(sheet: TableSheet, filter: TableFilter): string {
  const name = columnLabel(sheet, filter.column)
  const shown = (n: number) => shownNumber(sheet, filter.column, n)
  switch (filter.test) {
    case 'contains':
    case 'is':
      return `${name} ${filter.test} “${filter.text}”`
    case 'empty':
      return `${name} is empty`
    case 'filled':
      return `${name} is not empty`
    case 'between':
      return `${name} between ${shown(filter.value)} and ${shown(filter.to)}`
    default:
      return `${name} ${SIGNS[filter.test]} ${shown(filter.value)}`
  }
}

export function readNumber(sheet: TableSheet, column: number, text: string): number | null {
  const typed = fold(text)
  if (typed === '') return null
  for (let i = headerOf(sheet); i < sheet.rows.length; i++) {
    const cell = cellOf(sheet, i, column)
    if (Array.isArray(cell) && fold(cell[1]) === typed) return cell[0]
  }
  const percent = typed.endsWith('%')
  const plain = PLAIN_NUMBER.exec(percent ? typed.slice(0, -1).trim() : typed)
  if (!plain) return null
  const n = Number(`${plain[1]}${plain[2].replace(/,/g, '')}${plain[3] ?? ''}`)
  return Number.isFinite(n) ? (percent ? n / 100 : n) : null
}

export function typedRule(
  sheet: TableSheet,
  column: number,
  test: FilterRule['test'],
  value: string,
  to: string,
): FilterRule | null {
  switch (test) {
    case 'contains':
    case 'is': {
      const text = Array.from(value.trim()).slice(0, MAX_FILTER_TEXT).join('')
      return text === '' ? null : { test, text }
    }
    case 'empty':
    case 'filled':
      return { test }
    case 'between': {
      const from = readNumber(sheet, column, value)
      const end = readNumber(sheet, column, to)
      return from === null || end === null ? null : { test, value: Math.min(from, end), to: Math.max(from, end) }
    }
    default: {
      const n = readNumber(sheet, column, value)
      return n === null ? null : { test, value: n }
    }
  }
}
