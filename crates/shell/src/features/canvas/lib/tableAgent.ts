/**
 * A table card as the canvas agent sees it: each sheet's size, columns and header, its rows read
 * in parts, keyed by the row numbers the card shows, and queries on the engine the card's own sort,
 * filters and stats use. The cells cannot change.
 */

import { fail, finite, readRoom, type Room } from '@/features/canvas/lib/agentTool'
import type { CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import type { ToolOutcome } from '@/features/canvas/lib/canvasAgent'
import {
  cellText,
  columnName,
  MAX_FILTER_TEXT,
  NUMBER_TESTS,
  sheetName,
  shownSheet,
  type CardTable,
  type NumberTest,
  type TableCell,
  type TableFilter,
  type TableSheet,
  type TableSort,
} from '@/features/canvas/lib/canvasTable'
import {
  blank,
  cellOf,
  columnLabel,
  filterLabel,
  queryRows,
  readNumber,
  rowOrder,
  sortLabel,
} from '@/features/canvas/lib/tableQuery'
import { columnStats } from '@/features/canvas/lib/tableStats'

/** A selected table's rows in the request. */
const CONTEXT_ROWS = 2_000
/** A selected table's header in the request. */
const CONTEXT_HEADER = 600
const HEADER_CHARS = 2_000
/** The least of a long cell a cut row keeps. */
const MIN_CUT = 20
const MAX_QUERY_PARTS = 20
const COLUMN_LETTERS = /^[A-Z]{1,3}$/

type Rows = Record<number, TableCell[]>
type Row = [number, TableCell[]]

interface Listed {
  rows: Row[]
  /** Where in the rows asked for a cut stopped. */
  stop?: number
}

interface Query {
  filters: TableFilter[]
  sort?: TableSort
  stats: number[]
  group: number | null
  limit?: number
}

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

const widthOf = (sheet: TableSheet) => sheet.rows.reduce((most, row) => Math.max(most, row.length), 0)
const span = (from: number, to: number) => Array.from({ length: Math.max(0, to - from + 1) }, (_, k) => from + k)
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`

function columnsOf(sheet: TableSheet): string {
  const width = widthOf(sheet)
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
 * The rows at `indices` without the empty ones, as many as `room` holds and at most `most`.
 * `oneAtLeast` takes the first row whatever its size.
 */
function listRows(
  sheet: TableSheet,
  indices: readonly number[],
  room: Room,
  oneAtLeast: boolean,
  most = Infinity,
): Listed {
  const rows: Row[] = []
  for (let k = 0; k < indices.length; k++) {
    const whole = trimmed(sheet.rows[indices[k]])
    if (whole.length === 0) continue
    const n = numberOf(sheet, indices[k])
    const size = String(n).length + JSON.stringify(whole).length + 4
    if (rows.length >= most || (size > room.left && (rows.length > 0 || !oneAtLeast))) return { rows, stop: k }
    const cells = size > room.left ? within(whole, room.left - String(n).length - 4) : whole
    room.left = Math.max(0, room.left - size)
    rows.push([n, cells])
  }
  return { rows }
}

/** `sheet.rows[from]` to `sheet.rows[to]` as `listRows` keeps them; `next_row` is where a cut stopped. */
function rowsOf(sheet: TableSheet, from: number, to: number, room: Room, oneAtLeast: boolean): RowsRead {
  const indices = span(from, to)
  const { rows, stop } = listRows(sheet, indices, room, oneAtLeast)
  return { rows: Object.fromEntries(rows), ...(stop !== undefined && { next_row: numberOf(sheet, indices[stop]) }) }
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

const whereOf = (card: CanvasCard, table: CardTable, at: number) =>
  table.sheets.length > 1 ? `“${named(card)}”, ${sheetName(table.sheets[at], at)}` : `“${named(card)}”`

function sheetAt(table: CardTable, n: unknown): number {
  if (n === undefined || n === null) return shownSheet(table)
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
  const where = whereOf(card, table, at)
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

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v)
const lettersAt = (letters: string) => Array.from(letters).reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1
const fold = (text: string) => text.trim().toLowerCase()

/** A column by its letters, else by its header's text. */
function columnOf(sheet: TableSheet, raw: unknown): number {
  const name = typeof raw === 'string' ? raw.trim() : ''
  if (COLUMN_LETTERS.test(name)) {
    const column = lettersAt(name) - sheet.at[1]
    if (column >= 0 && column < widthOf(sheet)) return column
  }
  const labelled =
    sheet.header && name !== '' ? sheet.rows[0].findIndex((c) => c !== null && fold(cellText(c)) === fold(name)) : -1
  if (labelled >= 0) return labelled
  const or = sheet.header ? ' or a header’s text' : ''
  return fail(`there is no column ${JSON.stringify(raw)}; give a letter from ${columnsOf(sheet)}${or}`)
}

function filterOf(sheet: TableSheet, raw: unknown): TableFilter {
  if (!isRecord(raw)) return fail('each filter is an object with a column and a test')
  const column = columnOf(sheet, raw.column)
  const { test } = raw
  const number = (v: unknown, field: string): number => {
    const n = finite(v) ? v : typeof v === 'string' ? readNumber(sheet, column, v) : null
    return n ?? fail(`${String(test)} needs a number in ${field}`)
  }
  switch (test) {
    case 'contains':
    case 'is': {
      const text = typeof raw.text === 'string' ? Array.from(raw.text.trim()).slice(0, MAX_FILTER_TEXT).join('') : ''
      return text === '' ? fail(`${test} needs text`) : { test, text, column }
    }
    case 'empty':
    case 'filled':
      return { test, column }
    case 'between': {
      const [from, to] = [number(raw.value, 'value'), number(raw.to, 'to')]
      return { test, value: Math.min(from, to), to: Math.max(from, to), column }
    }
    default:
      if (!NUMBER_TESTS.includes(test as NumberTest)) return fail(`there is no test ${JSON.stringify(test)}`)
      return { test: test as NumberTest, value: number(raw.value, 'value'), column }
  }
}

/** An optional field, null being left out. */
const given = (v: unknown) => (v === null ? undefined : v)

function listOf(raw: unknown, what: string): unknown[] {
  if (raw === undefined) return []
  if (!Array.isArray(raw)) return fail(`${what} must be a list`)
  if (raw.length > MAX_QUERY_PARTS) return fail(`at most ${MAX_QUERY_PARTS} ${what}`)
  return raw
}

function queryOf(sheet: TableSheet, args: Record<string, unknown>): Query {
  const [sort, group, limit] = [given(args.sort), given(args.group_by), given(args.limit)]
  if (sort !== undefined && !isRecord(sort)) return fail('sort is an object with a column')
  if (limit !== undefined && !(Number.isInteger(limit) && (limit as number) >= 0))
    return fail('limit is a whole number from 0')
  return {
    filters: listOf(given(args.filters), 'filters').map((f) => filterOf(sheet, f)),
    ...(sort && { sort: { column: columnOf(sheet, sort.column), ...(sort.down === true && { down: true as const }) } }),
    stats: listOf(given(args.stats), 'stats').map((c) => columnOf(sheet, c)),
    group: group === undefined ? null : columnOf(sheet, group),
    ...(limit !== undefined && { limit: limit as number }),
  }
}

const statsOf = (sheet: TableSheet, columns: readonly number[], rows: readonly number[]) =>
  Object.fromEntries(columns.map((c) => [columnName(sheet.at[1] + c), columnStats(sheet, c, rows)]))

/** The rows grouped by one column's text, case ignored, in the order first met; as many as `room` holds. */
function groupsOf(sheet: TableSheet, query: Query & { group: number }, rows: readonly number[], room: Room) {
  const groups = new Map<string, { value: string | null; rows: number[] }>()
  for (const i of rows) {
    const cell = cellOf(sheet, i, query.group)
    const value = blank(cell) ? null : cellText(cell).trim()
    const key = value === null ? '' : value.toLowerCase()
    const group = groups.get(key)
    if (group) group.rows.push(i)
    else groups.set(key, { value, rows: [i] })
  }
  const listed = []
  for (const { value, rows: grouped } of groups.values()) {
    if (listed.length >= (query.limit ?? Infinity)) break
    const entry = {
      value,
      rows: grouped.length,
      ...(query.stats.length > 0 && { stats: statsOf(sheet, query.stats, grouped) }),
    }
    const size = JSON.stringify(entry).length + 1
    if (size > room.left) break
    room.left -= size
    listed.push(entry)
  }
  return { groups: listed, ...(groups.size > listed.length && { more_groups: groups.size - listed.length }) }
}

function queryDetails(sheet: TableSheet, query: Query): string[] {
  return [
    ...query.filters.map((f) => filterLabel(sheet, f)),
    ...(query.sort ? [`Sorted by ${sortLabel(sheet, query.sort)}`] : []),
    ...(query.group !== null ? [`Grouped by ${columnLabel(sheet, query.group)}`] : []),
  ]
}

export function queryTable(doc: CanvasDoc, args: Record<string, unknown>): ToolOutcome {
  const card = tableCard(doc, args.id)
  const table = tableOf(card)
  const at = sheetAt(table, args.sheet)
  const sheet = table.sheets[at]
  const query = queryOf(sheet, args)
  const matching = queryRows(sheet, query).filter((i) => sheet.rows[i].some((c) => c !== null))
  const room = readRoom()
  const head = { id: card.id, ...sheetHead(sheet, at), matching: matching.length }
  const stats = query.stats.length > 0 ? statsOf(sheet, query.stats, matching) : undefined
  room.left -= JSON.stringify({ ...head, stats }).length
  const { group } = query
  let answer = {}
  if (group !== null) answer = groupsOf(sheet, { ...query, group }, matching, room)
  else if (query.limit !== undefined || !stats) {
    const { rows } = listRows(sheet, matching, room, true, query.limit)
    const more = matching.length - rows.length
    answer = { rows, ...(more > 0 && { more_rows: more }) }
  }
  const result = JSON.stringify({ ...head, ...(stats && { stats }), ...answer })
  return { doc, result, summary: `Queried ${whereOf(card, table, at)}`, details: queryDetails(sheet, query) }
}

const cut = (text: string, max: number) => (text.length <= max ? text : `${text.slice(0, max)}…`)

/** The user's own sort and filters on a sheet, said, with the filters as query_table takes them. */
function userView(sheet: TableSheet, shown: number, count: number): string[] {
  const said: string[] = []
  if (sheet.sort) said.push(`The user has sorted it by ${sortLabel(sheet, sheet.sort)}.`)
  const filters = sheet.filters ?? []
  if (filters.length === 0) return said
  const labels = filters.map((f) => filterLabel(sheet, f)).join(' and ')
  const asQuery = filters.map(({ column, ...rule }) => ({ column: columnName(sheet.at[1] + column), ...rule }))
  said.push(`The user has filtered it to ${labels}, so the card shows ${shown} of ${plural(count, 'row')}.`)
  said.push(`As query_table filters: ${JSON.stringify(asQuery)}`)
  return said
}

/**
 * A selected table in the request: its name, the sheet shown, that sheet's header, the user's
 * sort and filters, and its first rows as the card shows them.
 */
export function tableContext(card: CanvasCard): string {
  const table = tableOf(card)
  const at = shownSheet(table)
  const sheet = table.sheets[at]
  const head = sheetHead(sheet, at)
  const order = rowOrder(sheet)
  const indices = order ?? span(headerOf(sheet), sheet.rows.length - 1)
  const { rows, stop } = listRows(sheet, indices, { left: CONTEXT_ROWS }, false)
  const lines = rows.map(([n, cells]) => `${n}: ${JSON.stringify(cells)}`)
  const rowCount = plural(head.row_count, 'row')
  const said = [
    card.text,
    `Shown: sheet ${at + 1} of ${table.sheets.length}, “${head.name}”, ${rowCount}, columns ${head.columns}.`,
  ]
  if (head.header) said.push(`Its header: ${cut(JSON.stringify(head.header), CONTEXT_HEADER)}`)
  if (order) said.push(...userView(sheet, order.length, head.row_count))
  if (lines.length > 0) said.push(`Its rows${order ? ' as the card shows them' : ''}, by number:\n${lines.join('\n')}`)
  if (stop !== undefined && order) {
    said.push(`${indices.length - stop} more rows the card shows are not listed; query_table gives them.`)
  } else if (stop !== undefined) said.push(`More from row ${numberOf(sheet, indices[stop])}; read_rows has them.`)
  else if (lines.length === 0) said.push(sheet.filters?.length ? 'No rows pass its filters.' : 'It has no rows.')
  return said.join('\n')
}
