// Tables: spreadsheets opened as cards, read back from a stored canvas (`features/canvas/lib/canvasTable.ts`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import { emptyDoc, parseDoc, serializeDoc } from '../../src/features/canvas/lib/canvas.ts'
import {
  CSV_SLICE,
  cellText,
  gridSize,
  columnName,
  columnWidths,
  hasRoom,
  isNumberCell,
  isTableFile,
  looksLikeHeader,
  MAX_CELL_CHARS,
  MAX_COLUMNS,
  MAX_DOC_BYTES,
  MAX_ROWS,
  MAX_SHEET_NAME,
  MAX_SHEETS,
  MAX_TABLE_BYTES,
  MAX_TABLE_FILE,
  MIN_TABLE_HEIGHT,
  openedNotice,
  readTable,
  shownSheet,
  showSheet,
  TABLE_ROW,
  tableCard,
  tableFit,
  tableFromReply,
  tableKind,
  tableName,
} from '../../src/features/canvas/lib/canvasTable.ts'

const sheet = (rows, extra = {}) => ({ name: 'Sheet1', at: [0, 0], rows, size: [rows.length, Math.max(0, ...rows.map((r) => r.length))], ...extra })
const table = (sheets, extra = {}) => ({ sheets, ...extra })
const grades = sheet([
  ['Name', 'Score', 'When'],
  ['Ada', 91, [45000, '2023-03-15']],
  ['Ben', [78.5, '78.50'], null],
])

describe('reading a stored table', () => {
  test('a table reads back as stored', () => {
    const stored = table([{ ...grades, header: true, widths: [60, 70, 90] }], { kind: 'xlsx', at: 0 })
    assert.deepEqual(readTable(stored), stored)
  })

  test('cells it cannot read become empty, long text is cut', () => {
    const odd = sheet([[{}, NaN, [1], ['x', 'y'], 'z'.repeat(MAX_CELL_CHARS + 5), true, [2, 'two']]])
    const read = readTable(table([odd]))
    assert.deepEqual(read.sheets[0].rows[0].slice(0, 4), [null, null, null, null])
    assert.equal(read.sheets[0].rows[0][4].length, MAX_CELL_CHARS)
    assert.deepEqual(read.sheets[0].rows[0].slice(5), [null, [2, 'two']])
  })

  test('limits hold however the record was written', () => {
    const long = sheet(Array.from({ length: MAX_ROWS + 3 }, () => ['a']))
    const wide = sheet([Array.from({ length: MAX_COLUMNS + 3 }, () => 1)])
    const many = Array.from({ length: MAX_SHEETS + 2 }, () => grades)
    assert.equal(readTable(table([long])).sheets[0].rows.length, MAX_ROWS)
    assert.equal(readTable(table([wide])).sheets[0].rows[0].length, MAX_COLUMNS)
    assert.equal(readTable(table(many)).sheets.length, MAX_SHEETS)
    const named = readTable(table([{ ...grades, name: 'n'.repeat(MAX_SHEET_NAME + 9) }]))
    assert.equal(named.sheets[0].name.length, MAX_SHEET_NAME)
  })

  test('sizes, starts, widths and the sheet shown are bounded', () => {
    const odd = { ...grades, at: [-4, 2.5], size: [1, 1], widths: [5, 'x', 9999] }
    const read = readTable(table([odd], { at: 7, kind: 'xlsm' })).sheets[0]
    assert.deepEqual(read.at, [0, 0])
    assert.deepEqual(read.size, [3, 3], 'never less than what is kept')
    assert.deepEqual(read.widths, [40, 96, 400])
    assert.equal(readTable(table([grades], { at: 7 })).at, 0)
    assert.equal(readTable(table([grades], { kind: 'xlsm' })).kind, undefined)
  })

  test('a header needs rows under it', () => {
    assert.equal(readTable(table([sheet([['Name']], { header: true })])).sheets[0].header, undefined)
    assert.equal(readTable(table([sheet([], { header: true })])).sheets[0].header, undefined)
  })

  test('cells past what a table may hold are left out', () => {
    const row = ['x'.repeat(MAX_CELL_CHARS)]
    const heavy = sheet(Array.from({ length: 2000 }, () => row))
    const read = readTable(table([heavy, heavy]))
    const kept = read.sheets.reduce((n, s) => n + s.rows.length, 0)
    assert.ok(kept < 2 * 2000, `${kept}`)
    assert.ok(kept * MAX_CELL_CHARS <= MAX_TABLE_BYTES)
    assert.ok(kept * MAX_CELL_CHARS > MAX_TABLE_BYTES * 0.9)
  })

  test('a record without sheets is no table', () => {
    assert.equal(readTable(null), null)
    assert.equal(readTable(table([])), null)
    assert.equal(readTable(table('rows')), null)
    assert.equal(readTable(table([{ name: 'x' }])), null)
  })

  test('a canvas keeps a table card', () => {
    const card = { id: 'a', x: 0, y: 0, w: 400, h: 300, text: 'Grades', kind: 'table', table: table([grades]) }
    const doc = parseDoc(serializeDoc({ ...emptyDoc(), cards: [card] }))
    assert.deepEqual(doc.cards[0].table.sheets[0].rows, grades.rows)
    assert.equal(doc.cards[0].kind, 'table')
    const broken = parseDoc(serializeDoc({ ...emptyDoc(), cards: [{ ...card, table: { sheets: 'no' } }] }))
    assert.equal(broken.cards.length, 0)
  })
})

describe('cells', () => {
  test('columns are named as a spreadsheet names them', () => {
    assert.deepEqual([0, 25, 26, 701, 702, 16383].map(columnName), ['A', 'Z', 'AA', 'ZZ', 'AAA', 'XFD'])
  })

  test('a cell reads as its file showed it', () => {
    assert.deepEqual([null, 12, 'a', [0.5, '50%']].map(cellText), ['', '12', 'a', '50%'])
    assert.deepEqual([null, 12, 'a', [0.5, '50%']].map(isNumberCell), [false, true, false, true])
  })

  test('a first row of labels over numbers is a header', () => {
    assert.equal(looksLikeHeader(grades.rows), true)
    assert.equal(looksLikeHeader([['Name', null, 'Score'], ['Ada', 1, 2]]), true)
    assert.equal(looksLikeHeader([['Ada', 91], ['Ben', 78]]), false)
    assert.equal(looksLikeHeader([['City', 'Country'], ['Paris', 'France']]), false)
    assert.equal(looksLikeHeader([['Name', 'Score']]), false)
    assert.equal(looksLikeHeader([[null, null], [1, 2]]), false)
  })

  test('columns are as wide as what they show, within bounds', () => {
    const measure = (text) => text.length * 7
    const widths = columnWidths({ ...grades, header: true }, measure)
    assert.deepEqual(widths, [52, 59, 94])
    const wide = columnWidths(sheet([['x'.repeat(200)], [1]]), measure)
    assert.deepEqual(wide, [400])
    assert.deepEqual(columnWidths(sheet([[]]), measure), [])
  })
})

describe('files', () => {
  test('spreadsheets are told by type or name', () => {
    const file = (name, type = '') => ({ name, type })
    assert.equal(tableKind(file('a.xlsx')), 'xlsx')
    assert.equal(tableKind(file('a.XLSM')), 'xlsx')
    assert.equal(tableKind(file('a', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet')), 'xlsx')
    assert.equal(tableKind(file('a.xlsb')), 'xlsb')
    assert.equal(tableKind(file('a', 'application/vnd.ms-excel')), 'xls')
    assert.equal(tableKind(file('a.ods')), 'ods')
    assert.equal(tableKind(file('a.csv')), 'csv')
    assert.equal(tableKind(file('a.tsv')), 'csv')
    assert.equal(tableKind(file('a', 'text/csv')), 'csv')
    assert.equal(tableKind(file('a.csv', 'application/vnd.ms-excel')), 'csv', 'the name decides before the type')
    assert.equal(tableKind(file('a.xlsx', 'application/vnd.ms-excel')), 'xlsx')
    assert.equal(tableKind(file('a.pdf', 'application/pdf')), null)
    assert.equal(isTableFile(file('notes.txt', 'text/plain')), false)
    assert.equal(tableName('  Q3  grades.xlsx '), 'Q3 grades')
    assert.equal(tableName('.csv'), 'Table')
  })

  test('limits mirror the reader in Rust', () => {
    const core = readFileSync(new URL('../../../core/src/canvas/table/mod.rs', import.meta.url), 'utf8')
    const reader = readFileSync(new URL('../../src-tauri/src/canvas/table/mod.rs', import.meta.url), 'utf8')
    const board = readFileSync(new URL('../../../core/src/canvas/board.rs', import.meta.url), 'utf8')
    const constant = (source, name) => {
      const found = source.match(new RegExp(`const ${name}: usize = ([^;]+);`))
      assert.ok(found, name)
      return Function(`return ${found[1].replaceAll('_', '')}`)()
    }
    assert.equal(constant(core, 'MAX_ROWS'), MAX_ROWS)
    assert.equal(constant(core, 'MAX_COLUMNS'), MAX_COLUMNS)
    assert.equal(constant(core, 'MAX_CELL_CHARS'), MAX_CELL_CHARS)
    assert.equal(constant(core, 'MAX_SHEETS'), MAX_SHEETS)
    assert.equal(constant(core, 'MAX_SHEET_NAME'), MAX_SHEET_NAME)
    assert.equal(constant(core, 'MAX_TABLE_BYTES'), MAX_TABLE_BYTES)
    assert.equal(constant(reader, 'MAX_BYTES'), MAX_TABLE_FILE)
    assert.equal(constant(board, 'MAX_DOC_BYTES'), MAX_DOC_BYTES)
    assert.ok(CSV_SLICE < MAX_TABLE_FILE)
  })
})

describe('what Rust sends back', () => {
  test('an opened file becomes a table, with what was left out', () => {
    const { table: read, skipped } = tableFromReply({ status: 'opened', sheets: [grades], skipped: 2 })
    assert.deepEqual(read.sheets[0].rows, grades.rows)
    assert.equal(skipped, 2)
  })

  test('a file that did not open says why', () => {
    assert.throws(() => tableFromReply({ status: 'locked' }), /locked with a password/)
    assert.throws(() => tableFromReply({ status: 'empty' }), /has nothing in it/)
    assert.throws(() => tableFromReply({ status: 'unreadable' }), /could not open/)
    assert.throws(() => tableFromReply({ status: 'opened', sheets: [] }), /could not open/)
    assert.throws(() => tableFromReply(null), /could not open/)
  })

  test('the notice says what opened', () => {
    const whole = table([grades])
    assert.equal(openedNotice('Grades', whole, 0, false), 'Opened Grades.')
    const cut = table([{ ...grades, size: [54_321, 3] }])
    assert.equal(openedNotice('Grades', cut, 0, false), 'Opened the first 3 of 54,321 rows of Grades.')
    const narrow = table([{ ...grades, size: [3, 300] }])
    assert.equal(openedNotice('Grades', narrow, 0, false), 'Opened the first 3 of 300 columns of Grades.')
    const both = table([{ ...grades, size: [9, 3] }, { ...grades, size: [9, 3] }])
    assert.equal(openedNotice('Book', both, 0, false), 'Opened Book; its long sheets show their first rows.')
    assert.equal(openedNotice('Book', whole, 3, false), 'Opened Book. 3 more sheets were left out.')
    assert.equal(openedNotice('Book', whole, 1, false), 'Opened Book. 1 more sheet was left out.')
    assert.equal(openedNotice('Big', whole, 0, true), 'Opened the first 3 rows of Big.')
  })
})

describe('cards', () => {
  test('a new card shows about twenty rows and its columns', () => {
    const long = sheet(Array.from({ length: 100 }, (_, i) => [i, 'x']), { widths: [60, 80] })
    const card = tableCard('t', { x: 500, y: 300 }, 'Long', table([long]))
    assert.equal(card.kind, 'table')
    assert.equal(card.text, 'Long')
    assert.equal(card.x, 500 - card.w / 2)
    const short = tableCard('s', { x: 0, y: 0 }, 'Short', table([sheet([[1]], { widths: [60] })]))
    assert.ok(card.h >= 21 * TABLE_ROW, `${card.h}`)
    assert.ok(card.h < 23 * TABLE_ROW + 120, `${card.h}`)
    assert.equal(short.h, MIN_TABLE_HEIGHT)
    const tabs = tableCard('m', { x: 0, y: 0 }, 'Many', table([long, long]))
    assert.ok(tabs.h > card.h, 'sheet tabs take a row')
    const wide = tableCard('w', { x: 0, y: 0 }, 'Wide', table([sheet([[1]], { widths: Array(50).fill(400) })]))
    assert.ok(wide.w <= 960)
  })

  test('fitting sizes the card to its largest sheet, whichever is shown', () => {
    const small = sheet([[1]], { widths: [60] })
    const long = sheet(Array.from({ length: 100 }, (_, i) => [i]), { widths: [60] })
    const wide = sheet([[1, 2, 3]], { widths: [200, 200, 200] })
    const card = tableCard('t', { x: 0, y: 0 }, 'T', table([small, long, wide]))
    const fit = tableFit(card)
    assert.deepEqual(tableFit({ ...card, table: { ...card.table, at: 1 } }), fit)
    assert.deepEqual(tableFit({ ...card, table: { ...card.table, at: 2 } }), fit)
    assert.equal(fit.h, tableFit({ table: table([long, small]) }).h, 'as tall as the longest')
    assert.equal(fit.w, tableFit({ table: table([wide, small]) }).w, 'as wide as the widest')
  })

  test('a grid is only as large as its cells', () => {
    const headed = sheet([['Name', 'Score'], ['Ada', 1], ['Ben', 2]], { header: true, widths: [80, 60] })
    assert.deepEqual(gridSize(headed), { w: 2 + 24 + 140, h: 2 + 3 * TABLE_ROW })
    const { header: _, ...lettered } = headed
    assert.deepEqual(gridSize(lettered), { w: 2 + 24 + 140, h: 2 + 4 * TABLE_ROW })
  })

  test('the sheet shown changes without a new document when it is the same', () => {
    const card = tableCard('t', { x: 0, y: 0 }, 'T', table([grades, grades]))
    const doc = { ...emptyDoc(), cards: [card] }
    const moved = showSheet(doc, 't', 1)
    assert.equal(shownSheet(moved.cards[0].table), 1)
    assert.equal(showSheet(moved, 't', 1), moved)
    assert.equal(showSheet(doc, 't', 9), doc)
  })

  test('a canvas has room for a table only within its limit', () => {
    const card = tableCard('t', { x: 0, y: 0 }, 'T', table([grades]))
    assert.equal(hasRoom({ ...emptyDoc(), cards: [card] }), true)
    const filler = { ...card, id: 'f', text: '', table: table([sheet([['é'.repeat(MAX_CELL_CHARS)]])]) }
    const heavy = { ...emptyDoc(), cards: Array.from({ length: Math.ceil(MAX_DOC_BYTES / (2 * MAX_CELL_CHARS)) + 1 }, (_, i) => ({ ...filler, id: `f${i}` })) }
    assert.equal(hasRoom(heavy), false, 'counted in bytes, as Rust counts them')
  })
})
