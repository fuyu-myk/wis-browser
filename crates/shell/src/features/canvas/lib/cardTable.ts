/** A table card's record: a spreadsheet's sheets as rows of cells, the sheet shown, and its columns' widths. */

/** Nothing, a number, text, or a number with how its file showed it. */
export type TableCell = null | number | string | [number, string]

/** The kind of file a table came from; Excel's macro and template variants read as `xlsx`. */
export type TableKind = 'xlsx' | 'xlsb' | 'xls' | 'ods' | 'csv'

export type NumberTest = '=' | '!=' | '<' | '<=' | '>' | '>='

export type FilterRule =
  | { test: 'contains' | 'is'; text: string }
  | { test: NumberTest; value: number }
  | { test: 'between'; value: number; to: number }
  | { test: 'empty' | 'filled' }

export type TableFilter = FilterRule & { column: number }

export interface TableSort {
  column: number
  down?: true
}

export interface TableSheet {
  name: string
  /** The row and column of its first cell, A1 being `[0, 0]`. */
  at: [number, number]
  rows: TableCell[][]
  /** The rows and columns it had in its file, kept or not. */
  size: [number, number]
  /** Whether its first row names the columns. */
  header?: true
  /** Each column's width in pixels. */
  widths?: number[]
  sort?: TableSort
  filters?: TableFilter[]
}

export interface CardTable {
  sheets: TableSheet[]
  kind?: TableKind
  /** The sheet shown. */
  at?: number
}

export const MAX_ROWS = 20_000
export const MAX_COLUMNS = 256
export const MAX_CELL_CHARS = 1_000
export const MAX_SHEETS = 32
export const MAX_SHEET_NAME = 64
export const MAX_TABLE_BYTES = 1_500_000
export const MAX_FILTER_TEXT = 200
const SHEET_ROWS = 1_048_576
const SHEET_COLUMNS = 16_384

export const MIN_COLUMN = 40
export const MAX_COLUMN = 400
export const DEFAULT_COLUMN = 96
const COLUMN_PAD = 24
/** Rows looked at to size a column. */
const SAMPLED_ROWS = 200
/** Rows below the first looked at for numbers under its labels. */
const HEADER_LOOK = 20

const KINDS: readonly TableKind[] = ['xlsx', 'xlsb', 'xls', 'ods', 'csv']
export const NUMBER_TESTS: readonly NumberTest[] = ['=', '!=', '<', '<=', '>', '>=']

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n)
const isRecord = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v)

const cut = (text: string, max: number): string =>
  text.length <= max ? text : Array.from(text).slice(0, max).join('')

function readCell(raw: unknown): TableCell {
  if (typeof raw === 'number') return Number.isFinite(raw) ? raw : null
  if (typeof raw === 'string') return cut(raw, MAX_CELL_CHARS)
  if (Array.isArray(raw) && raw.length === 2 && finite(raw[0]) && typeof raw[1] === 'string') {
    return [raw[0], cut(raw[1], MAX_CELL_CHARS)]
  }
  return null
}

/** `[row, column]` within a sheet's bounds, else the sheet's start. */
function readStart(raw: unknown): [number, number] {
  const fits = (n: unknown, bound: number) => Number.isInteger(n) && (n as number) >= 0 && (n as number) < bound
  return Array.isArray(raw) && fits(raw[0], SHEET_ROWS) && fits(raw[1], SHEET_COLUMNS) ? [raw[0], raw[1]] : [0, 0]
}

function leastBytes(cell: TableCell): number {
  if (cell === null) return 4
  if (typeof cell === 'number') return 1
  return typeof cell === 'string' ? cell.length + 2 : cell[1].length + 6
}

function readRows(raw: readonly unknown[], left: { bytes: number }): TableCell[][] {
  const rows: TableCell[][] = []
  for (const entry of raw.slice(0, MAX_ROWS)) {
    const row = Array.isArray(entry) ? entry.slice(0, MAX_COLUMNS).map(readCell) : []
    const bytes = row.reduce<number>((sum, cell) => sum + leastBytes(cell), 2 + Math.max(0, row.length - 1))
    if (bytes > left.bytes) {
      left.bytes = 0
      break
    }
    left.bytes -= bytes
    rows.push(row)
  }
  return rows
}

function readRule(raw: Record<string, unknown>): FilterRule | null {
  const { test, value, to } = raw
  if (test === 'contains' || test === 'is') {
    const text = typeof raw.text === 'string' ? cut(raw.text.trim(), MAX_FILTER_TEXT) : ''
    return text === '' ? null : { test, text }
  }
  if (NUMBER_TESTS.includes(test as NumberTest)) return finite(value) ? { test: test as NumberTest, value } : null
  if (test === 'between') {
    return finite(value) && finite(to) ? { test, value: Math.min(value, to), to: Math.max(value, to) } : null
  }
  return test === 'empty' || test === 'filled' ? { test } : null
}

const inColumns = (n: unknown, width: number): n is number => Number.isInteger(n) && (n as number) >= 0 && (n as number) < width

function readSort(raw: unknown, width: number): TableSort | undefined {
  if (!isRecord(raw) || !inColumns(raw.column, width)) return undefined
  return raw.down === true ? { column: raw.column, down: true } : { column: raw.column }
}

/** Filters that can apply to `width` columns, the first for each column. */
function readFilters(raw: unknown, width: number): TableFilter[] {
  if (!Array.isArray(raw)) return []
  const filters: TableFilter[] = []
  for (const entry of raw.slice(0, MAX_COLUMNS)) {
    if (!isRecord(entry) || !inColumns(entry.column, width)) continue
    const { column } = entry
    const rule = readRule(entry)
    if (rule && !filters.some((f) => f.column === column)) filters.push({ ...rule, column })
  }
  return filters
}

function readSheet(raw: unknown, left: { bytes: number }): TableSheet | null {
  if (!isRecord(raw) || !Array.isArray(raw.rows)) return null
  const rows = readRows(raw.rows, left)
  const widest = rows.reduce((most, row) => Math.max(most, row.length), 0)
  const size = Array.isArray(raw.size) ? raw.size : []
  const counted = (n: unknown, bound: number, kept: number) =>
    Math.max(kept, Number.isInteger(n) ? clamp(n as number, 0, bound) : 0)
  const sheet: TableSheet = {
    name: typeof raw.name === 'string' ? cut(raw.name, MAX_SHEET_NAME) : '',
    at: readStart(raw.at),
    rows,
    size: [counted(size[0], SHEET_ROWS, rows.length), counted(size[1], SHEET_COLUMNS, widest)],
  }
  if (raw.header === true && rows.length > 1) sheet.header = true
  if (Array.isArray(raw.widths)) {
    sheet.widths = raw.widths
      .slice(0, widest)
      .map((w: unknown) => (finite(w) ? clamp(Math.round(w), MIN_COLUMN, MAX_COLUMN) : DEFAULT_COLUMN))
  }
  const sort = readSort(raw.sort, widest)
  if (sort) sheet.sort = sort
  const filters = readFilters(raw.filters, widest)
  if (filters.length > 0) sheet.filters = filters
  return sheet
}

/**
 * A stored table, checked: what breaks a limit is cut, what cannot be read is dropped, and
 * rows past `MAX_TABLE_BYTES` between the sheets are left out.
 */
export function readTable(raw: unknown): CardTable | null {
  if (!isRecord(raw) || !Array.isArray(raw.sheets)) return null
  const left = { bytes: MAX_TABLE_BYTES }
  const sheets: TableSheet[] = []
  for (const entry of raw.sheets.slice(0, MAX_SHEETS)) {
    if (left.bytes === 0) break
    const sheet = readSheet(entry, left)
    if (sheet) sheets.push(sheet)
  }
  if (sheets.length === 0) return null
  const table: CardTable = { sheets }
  if (KINDS.includes(raw.kind as TableKind)) table.kind = raw.kind as TableKind
  if (finite(raw.at)) table.at = clamp(Math.trunc(raw.at), 0, sheets.length - 1)
  return table
}

/** A column's letters: A to Z, then AA. */
export function columnName(index: number): string {
  let name = ''
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) name = String.fromCharCode(65 + ((n - 1) % 26)) + name
  return name
}

export const cellText = (cell: TableCell): string =>
  cell === null ? '' : typeof cell === 'number' ? String(cell) : typeof cell === 'string' ? cell : cell[1]

export const isNumberCell = (cell: TableCell): boolean => typeof cell === 'number' || Array.isArray(cell)

/** Whether the first row labels the columns: all text, with numbers under some of it. */
export function looksLikeHeader(rows: readonly (readonly TableCell[])[]): boolean {
  const [first, ...rest] = rows
  if (!first || rest.length === 0) return false
  const labels = first.filter((cell) => cell !== null)
  if (labels.length === 0 || labels.some((cell) => typeof cell !== 'string')) return false
  return rest
    .slice(0, HEADER_LOOK)
    .some((row) => row.some((cell, i) => isNumberCell(cell) && typeof first[i] === 'string'))
}

/**
 * Each column as wide as the widest of its first rows, within bounds.
 * `measure` gives a text's width in the table's font, bold for the header.
 */
export function columnWidths(sheet: TableSheet, measure: (text: string, bold: boolean) => number): number[] {
  const sampled = sheet.rows.slice(0, SAMPLED_ROWS)
  const widest = sampled.reduce((most, row) => Math.max(most, row.length), 0)
  const widths: number[] = Array.from({ length: widest }, () => 0)
  sampled.forEach((row, r) =>
    row.forEach((cell, c) => {
      if (cell !== null) widths[c] = Math.max(widths[c], measure(cellText(cell), r === 0 && sheet.header === true))
    }),
  )
  return widths.map((w) => clamp(Math.ceil(w) + COLUMN_PAD, MIN_COLUMN, MAX_COLUMN))
}
