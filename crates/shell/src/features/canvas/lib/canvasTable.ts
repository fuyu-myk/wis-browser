/**
 * Table cards: a spreadsheet or separated text file opened as rows of cells. Rust reads the file in
 * a confined child; the card keeps the cells. Switching sheets is not an undo step.
 */

import {
  MAX_CARD_HEIGHT,
  MAX_IMAGE_NAME,
  MIN_TABLE_HEIGHT,
  serializeDoc,
  type CanvasCard,
  type CanvasDoc,
} from '@/features/canvas/lib/canvas'
import { DEFAULT_COLUMN, readTable, type CardTable, type TableKind, type TableSheet } from '@/features/canvas/lib/cardTable'

export * from '@/features/canvas/lib/cardTable'
export { MIN_TABLE_HEIGHT }

/** Mirrors Rust's `table::MAX_BYTES`. */
export const MAX_TABLE_FILE = 40 * 1024 * 1024
/** The start of a longer separated text file that is read. */
export const CSV_SLICE = 8 * 1024 * 1024
/** Mirrors Rust's `board::MAX_DOC_BYTES`. */
export const MAX_DOC_BYTES = 8 * 1024 * 1024

export const TABLE_HEAD = 34
export const TABLE_ROW = 24
export const TABLE_TABS = 30
export const TABLE_CHIPS = 28
const TABLE_PAD = 10
const TABLE_BORDER = 2
const DIGIT = 8
const NUMBERS_PAD = 16
const SHOWN_ROWS = 20
export const MIN_TABLE_WIDTH = 320
export const MAX_TABLE_WIDTH = 960

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))

const BY_NAME = new Map<string, TableKind>([
  ['xlsx', 'xlsx'],
  ['xlsm', 'xlsx'],
  ['xltx', 'xlsx'],
  ['xltm', 'xlsx'],
  ['xlsb', 'xlsb'],
  ['xls', 'xls'],
  ['xlt', 'xls'],
  ['ods', 'ods'],
  ['csv', 'csv'],
  ['tsv', 'csv'],
])
const BY_TYPE = new Map<string, TableKind>([
  ['application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 'xlsx'],
  ['application/vnd.openxmlformats-officedocument.spreadsheetml.template', 'xlsx'],
  ['application/vnd.ms-excel.sheet.macroenabled.12', 'xlsx'],
  ['application/vnd.ms-excel.template.macroenabled.12', 'xlsx'],
  ['application/vnd.ms-excel.sheet.binary.macroenabled.12', 'xlsb'],
  ['application/vnd.ms-excel', 'xls'],
  ['application/vnd.oasis.opendocument.spreadsheet', 'ods'],
  ['text/csv', 'csv'],
  ['text/tab-separated-values', 'csv'],
])

/** The kind of table a file opens as, if any. */
export function tableKind(file: { type: string; name: string }): TableKind | null {
  const extension = /\.([a-z0-9]+)$/i.exec(file.name)?.[1].toLowerCase()
  return (extension && BY_NAME.get(extension)) || BY_TYPE.get(file.type.toLowerCase()) || null
}

export const isTableFile = (file: { type: string; name: string }): boolean => tableKind(file) !== null

export function tableName(file: string): string {
  const name = file.trim().replace(/\.[a-z0-9]+$/i, '').replace(/\s+/g, ' ').trim()
  return name === '' ? 'Table' : Array.from(name).slice(0, MAX_IMAGE_NAME).join('')
}

const UNREADABLE = 'Wis could not open that file.'

export interface OpenedTable {
  table: CardTable
  /** Sheets left out past the limit. */
  skipped: number
}

/** The table Rust read, checked like a stored one; throws why when none opened. */
export function tableFromReply(reply: unknown): OpenedTable {
  const fields = typeof reply === 'object' && reply !== null ? (reply as { status?: unknown; skipped?: unknown }) : {}
  if (fields.status === 'locked') throw new Error('That spreadsheet is locked with a password.')
  if (fields.status === 'empty') throw new Error('That spreadsheet has nothing in it.')
  const table = fields.status === 'opened' ? readTable(reply) : null
  if (!table) throw new Error(UNREADABLE)
  const skipped = typeof fields.skipped === 'number' && Number.isInteger(fields.skipped) ? clamp(fields.skipped, 0, 1000) : 0
  return { table, skipped }
}

const count = (n: number) => n.toLocaleString('en-GB')

export function openedNotice(name: string, table: CardTable, skipped: number, partial: boolean): string {
  const widest = (sheet: TableSheet) => sheet.rows.reduce((most, row) => Math.max(most, row.length), 0)
  const short = table.sheets.filter((sheet) => sheet.rows.length < sheet.size[0])
  const narrow = table.sheets.filter((sheet) => widest(sheet) < sheet.size[1])
  const [first] = table.sheets
  let said = `Opened ${name}.`
  if (partial && table.sheets.length === 1) said = `Opened the first ${count(first.rows.length)} rows of ${name}.`
  else if (short.length > 1) said = `Opened ${name}; its long sheets show their first rows.`
  else if (short.length === 1) {
    const [sheet] = short
    said = `Opened the first ${count(sheet.rows.length)} of ${count(sheet.size[0])} rows of ${name}.`
  } else if (narrow.length > 0) {
    const [sheet] = narrow
    said = `Opened the first ${count(widest(sheet))} of ${count(sheet.size[1])} columns of ${name}.`
  }
  if (skipped === 1) return `${said} 1 more sheet was left out.`
  return skipped > 1 ? `${said} ${count(skipped)} more sheets were left out.` : said
}

export const shownSheet = (table: CardTable): number => clamp(table.at ?? 0, 0, table.sheets.length - 1)

export const hasChips = (sheet: TableSheet): boolean => sheet.sort !== undefined || (sheet.filters?.length ?? 0) > 0

export const sheetName = (sheet: TableSheet, at: number): string => sheet.name || `Sheet ${at + 1}`

export function numbersWidth(sheet: TableSheet): number {
  const last = sheet.at[0] + sheet.rows.length
  return String(last).length * DIGIT + NUMBERS_PAD
}

export const widthsOf = (sheet: TableSheet): number[] => {
  const widest = sheet.rows.reduce((most, row) => Math.max(most, row.length), 0)
  return Array.from({ length: widest }, (_, i) => sheet.widths?.[i] ?? DEFAULT_COLUMN)
}

/** A sheet's grid with `body` rows, every row by default: its row numbers, columns, header row and border. */
export function gridSize(sheet: TableSheet, body = sheet.rows.length - (sheet.header ? 1 : 0)): { w: number; h: number } {
  const columns = widthsOf(sheet).reduce((sum, w) => sum + w, 0)
  return { w: TABLE_BORDER + numbersWidth(sheet) + columns, h: TABLE_BORDER + TABLE_ROW * (1 + body) }
}

export function tableFit(card: Pick<CanvasCard, 'table'>): { w: number; h: number } {
  const table = card.table
  if (!table) return { w: MIN_TABLE_WIDTH, h: MIN_TABLE_HEIGHT }
  const grids = table.sheets.map((sheet) => gridSize(sheet))
  const grid = { w: Math.max(...grids.map((g) => g.w)), h: Math.max(...grids.map((g) => g.h)) }
  const tabs = table.sheets.length > 1 ? TABLE_TABS : 0
  const chips = hasChips(table.sheets[shownSheet(table)]) ? TABLE_CHIPS : 0
  const w = 2 * TABLE_PAD + grid.w
  const h = TABLE_HEAD + chips + Math.min(grid.h, TABLE_BORDER + TABLE_ROW * (1 + SHOWN_ROWS)) + tabs + TABLE_PAD
  return {
    w: clamp(w, MIN_TABLE_WIDTH, MAX_TABLE_WIDTH),
    h: clamp(h, MIN_TABLE_HEIGHT, MAX_CARD_HEIGHT),
  }
}

/** A new table card centred on `at`. */
export function tableCard(id: string, at: { x: number; y: number }, name: string, table: CardTable): CanvasCard {
  const { w, h } = tableFit({ table })
  return { id, x: at.x - w / 2, y: at.y - h / 2, w, h, text: name, kind: 'table', table }
}

export function showSheet(doc: CanvasDoc, id: string, at: number): CanvasDoc {
  const card = doc.cards.find((c) => c.id === id)
  const table = card?.table
  if (!table || at < 0 || at >= table.sheets.length || shownSheet(table) === at) return doc
  return { ...doc, cards: doc.cards.map((c) => (c.id === id ? { ...c, table: { ...table, at } } : c)) }
}

/** Whether the canvas, as Rust stores it, is within its limit. */
export const hasRoom = (doc: CanvasDoc): boolean => new TextEncoder().encode(serializeDoc(doc)).length <= MAX_DOC_BYTES
