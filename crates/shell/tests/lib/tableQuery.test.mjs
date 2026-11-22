// Sorting and filtering a table card's sheet (`features/canvas/lib/tableQuery.ts`): rows keep the
// numbers their file gave them, and a sheet's sort and filters are kept with the canvas.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { emptyDoc, MAX_CARD_HEIGHT, MIN_TABLE_HEIGHT, parseDoc, serializeDoc } from '../../src/features/canvas/lib/canvas.ts'
import { gridSize, readTable, TABLE_CHIPS, TABLE_ROW, tableFit } from '../../src/features/canvas/lib/canvasTable.ts'
import {
  columnKind,
  columnLabel,
  filterLabel,
  filterSheet,
  readNumber,
  rowOrder,
  sortLabel,
  sortSheet,
  typedRule,
} from '../../src/features/canvas/lib/tableQuery.ts'

const sheet = (rows, extra = {}) => ({
  name: 'Sheet1',
  at: [0, 0],
  rows,
  size: [rows.length, Math.max(0, ...rows.map((r) => r.length))],
  ...extra,
})
const samples = (extra = {}) =>
  sheet(
    [
      ['Sample', 'Total', 'Notes'],
      ['item 10', 500, 'ok'],
      ['Item 2', [0.025, '2.50%'], null],
      [null, 40],
      ['item 1', [46027, '2026-01-05'], '  '],
      ['Beta', 'n/a', 'checked'],
    ],
    { header: true, ...extra },
  )
const card = (sheets) => ({ id: 't', x: 0, y: 0, w: 600, h: 400, kind: 'table', text: 'T', table: { sheets } })
const doc = (cards) => ({ ...emptyDoc(), cards })
const order = (extra) => rowOrder(samples(extra))

describe('sorting', () => {
  test('a sheet with no sort or filter shows its rows as they are', () => {
    assert.equal(rowOrder(samples()), null)
  })

  test('text sorts A to Z by its numbers too, whatever its case, empty cells last', () => {
    assert.deepEqual(order({ sort: { column: 0 } }), [5, 4, 2, 1, 3])
  })

  test('the other way round, empty cells stay last', () => {
    assert.deepEqual(order({ sort: { column: 0, down: true } }), [1, 2, 4, 5, 3])
  })

  test('numbers sort by value before text, formatted or not', () => {
    assert.deepEqual(order({ sort: { column: 1 } }), [2, 3, 1, 4, 5])
    assert.deepEqual(order({ sort: { column: 1, down: true } }), [5, 4, 1, 3, 2])
  })

  test('equal cells keep their file order either way', () => {
    const same = sheet([['a', 1], ['b', 1], ['c', 0], ['d', 1]], { sort: { column: 1, down: true } })
    assert.deepEqual(rowOrder(same), [0, 1, 3, 2])
  })
})

describe('filtering', () => {
  const only = (filter) => order({ filters: [filter] })

  test('contains and is read the text a cell shows, whatever its case', () => {
    assert.deepEqual(only({ column: 0, test: 'contains', text: 'ITEM' }), [1, 2, 4])
    assert.deepEqual(only({ column: 1, test: 'contains', text: '50%' }), [2])
    assert.deepEqual(only({ column: 0, test: 'is', text: ' item 2 ' }), [2])
  })

  test('numbers compare by value, and only numbers do', () => {
    assert.deepEqual(only({ column: 1, test: '>', value: 40 }), [1, 4])
    assert.deepEqual(only({ column: 1, test: '>=', value: 40 }), [1, 3, 4])
    assert.deepEqual(only({ column: 1, test: '<', value: 40 }), [2])
    assert.deepEqual(only({ column: 1, test: '<=', value: 40 }), [2, 3])
    assert.deepEqual(only({ column: 1, test: 'between', value: 1, to: 500 }), [1, 3])
    assert.deepEqual(only({ column: 1, test: 'between', value: 0.3 - 0.275, to: 0.3 - 0.275 }), [2])
  })

  test('equal allows for a float’s last digits, and not equal keeps what is not that number', () => {
    assert.deepEqual(only({ column: 1, test: '=', value: 0.3 - 0.275 }), [2])
    assert.deepEqual(only({ column: 1, test: '!=', value: 500 }), [2, 3, 4, 5])
  })

  test('blank text counts as empty, and a short row is empty past its end', () => {
    assert.deepEqual(only({ column: 2, test: 'empty' }), [2, 3, 4])
    assert.deepEqual(only({ column: 2, test: 'filled' }), [1, 5])
  })

  test('every filter must match, and the sort applies to what is left', () => {
    const filters = [
      { column: 0, test: 'contains', text: 'item' },
      { column: 1, test: '<', value: 1000 },
    ]
    assert.deepEqual(order({ filters, sort: { column: 1, down: true } }), [1, 2])
  })
})

describe('changing a sheet’s sort and filters', () => {
  const two = () => doc([card([samples(), sheet([['x']])])])
  const sheets = (d) => d.cards[0].table.sheets

  test('a sort is set on its sheet only, and cleared', () => {
    const sorted = sortSheet(two(), 't', 0, { column: 1, down: true })
    assert.deepEqual(sheets(sorted)[0].sort, { column: 1, down: true })
    assert.equal(sheets(sorted)[1].sort, undefined)
    assert.equal(sortSheet(sorted, 't', 0, { column: 1, down: true }), sorted)
    assert.equal('sort' in sheets(sortSheet(sorted, 't', 0, null))[0], false)
  })

  test('a column has one filter, replaced in place, and none leaves no list', () => {
    let d = filterSheet(two(), 't', 0, 1, { test: '>', value: 1 })
    d = filterSheet(d, 't', 0, 0, { test: 'contains', text: 'item' })
    d = filterSheet(d, 't', 0, 1, { test: 'empty' })
    assert.deepEqual(sheets(d)[0].filters, [
      { column: 1, test: 'empty' },
      { column: 0, test: 'contains', text: 'item' },
    ])
    d = filterSheet(filterSheet(d, 't', 0, 1, null), 't', 0, 0, null)
    assert.equal('filters' in sheets(d)[0], false)
  })

  test('the first chip grows the card by its row, and the last one going shrinks it back', () => {
    const height = (d) => d.cards[0].h
    let d = sortSheet(two(), 't', 0, { column: 0 })
    assert.equal(height(d), 400 + TABLE_CHIPS)
    d = filterSheet(d, 't', 0, 1, { test: 'empty' })
    d = sortSheet(d, 't', 0, null)
    assert.equal(height(d), 400 + TABLE_CHIPS)
    assert.equal(height(filterSheet(d, 't', 0, 1, null)), 400)
  })

  test('a sheet behind another, or a card at its tallest or shortest, keeps its size', () => {
    const sized = (h, at = 0) => doc([{ ...card([samples(), sheet([['x']])]), h, table: { sheets: [samples(), sheet([['x']])], at } }])
    assert.equal(sortSheet(sized(400, 1), 't', 0, { column: 0 }).cards[0].h, 400)
    assert.equal(sortSheet(sized(MAX_CARD_HEIGHT), 't', 0, { column: 0 }).cards[0].h, MAX_CARD_HEIGHT)
    const short = sortSheet(sized(MIN_TABLE_HEIGHT), 't', 0, { column: 0 })
    assert.equal(sortSheet({ ...short, cards: [{ ...short.cards[0], h: MIN_TABLE_HEIGHT }] }, 't', 0, null).cards[0].h, MIN_TABLE_HEIGHT)
  })

  test('a card or sheet that is not there leaves the canvas as it was', () => {
    const d = two()
    assert.equal(sortSheet(d, 'zz', 0, { column: 0 }), d)
    assert.equal(filterSheet(d, 't', 5, 0, { test: 'empty' }), d)
  })
})

describe('the sort and filters are kept with the canvas', () => {
  test('they read back as stored', () => {
    const filters = [
      { column: 0, test: 'contains', text: 'item' },
      { column: 1, test: 'between', value: 1, to: 9 },
      { column: 2, test: 'filled' },
    ]
    const stored = doc([card([samples({ sort: { column: 1, down: true }, filters })])])
    const [read] = parseDoc(serializeDoc(stored)).cards[0].table.sheets
    assert.deepEqual(read.sort, { column: 1, down: true })
    assert.deepEqual(read.filters, filters)
  })

  test('what cannot apply is dropped, and what can is put in bounds', () => {
    const [read] = readTable({
      sheets: [
        samples({
          sort: { column: 3 },
          filters: [
            { column: 0, test: 'is', text: '  ' },
            { column: 0, test: 'contains', text: 'x'.repeat(500) },
            { column: 0, test: 'is', text: 'second' },
            { column: 1, test: 'between', value: 9, to: 1 },
            { column: 2, test: 'like', text: 'a' },
            { column: 2, test: '>', value: 'big' },
            { column: 9, test: 'empty' },
            { column: 1.5, test: 'empty' },
            'nothing',
          ],
        }),
      ],
    }).sheets
    assert.equal(read.sort, undefined)
    assert.deepEqual(read.filters, [
      { column: 0, test: 'contains', text: 'x'.repeat(200) },
      { column: 1, test: 'between', value: 1, to: 9 },
    ])
  })
})

describe('what the card says', () => {
  test('a column is named by its header, else by its letter', () => {
    assert.equal(columnLabel(samples(), 1), 'Total')
    assert.equal(columnLabel(sheet([['a', 'b']], { at: [0, 3] }), 1), 'E')
    assert.equal(columnLabel(sheet([['', 'b'], [1, 2]], { header: true }), 0), 'A')
  })

  test('a column of mostly numbers sorts smallest first, text A to Z', () => {
    assert.equal(columnKind(samples(), 1), 'number')
    assert.equal(columnKind(samples(), 0), 'text')
    assert.equal(sortLabel(samples(), { column: 1 }), 'Total, smallest first')
    assert.equal(sortLabel(samples(), { column: 1, down: true }), 'Total, largest first')
    assert.equal(sortLabel(samples(), { column: 0, down: true }), 'Sample, Z to A')
  })

  test('a filter reads as a short sentence, numbers as the column shows them', () => {
    const label = (filter) => filterLabel(samples(), filter)
    assert.equal(label({ column: 0, test: 'contains', text: 'item' }), 'Sample contains “item”')
    assert.equal(label({ column: 0, test: 'is', text: 'Beta' }), 'Sample is “Beta”')
    assert.equal(label({ column: 1, test: '>=', value: 0.025 }), 'Total ≥ 2.50%')
    assert.equal(label({ column: 1, test: '!=', value: 1234.5 }), 'Total ≠ 1,234.5')
    assert.equal(label({ column: 1, test: 'between', value: 40, to: 46027 }), 'Total between 40 and 2026-01-05')
    assert.equal(label({ column: 2, test: 'empty' }), 'Notes is empty')
    assert.equal(label({ column: 2, test: 'filled' }), 'Notes is not empty')
  })

  test('a number is typed as the column shows it, or plainly', () => {
    const typed = (text) => readNumber(samples(), 1, text)
    assert.equal(typed('2026-01-05'), 46027)
    assert.equal(typed('2.50%'), 0.025)
    assert.equal(typed(' 1,200.5 '), 1200.5)
    assert.equal(typed('£12'), 12)
    assert.equal(typed('25%'), 0.25)
    assert.equal(typed('-3e2'), -300)
    assert.equal(typed('-£12'), -12)
    assert.equal(typed('12,345,678'), 12345678)
    for (const bad of ['', 'abc', '1.2.3', '12 apples', '%', '1,5', '5£5', '1,2345', '1 200']) assert.equal(typed(bad), null, bad)
  })
})

describe('a filter typed in the column menu', () => {
  const typed = (test, value = '', to = '') => typedRule(samples(), 1, test, value, to)

  test('text is trimmed and cut, and wanted', () => {
    assert.deepEqual(typed('contains', '  50x '), { test: 'contains', text: '50x' })
    assert.equal(typed('is', 'y'.repeat(300)).text.length, 200)
    assert.equal(typed('contains', '   '), null)
  })

  test('numbers are read as the column shows them, and a range either way round', () => {
    assert.deepEqual(typed('>=', '2.50%'), { test: '>=', value: 0.025 })
    assert.deepEqual(typed('between', '2026-01-05', '40'), { test: 'between', value: 40, to: 46027 })
    assert.equal(typed('<', 'lots'), null)
    assert.equal(typed('between', '1', ''), null)
  })

  test('empty or not needs nothing typed', () => {
    assert.deepEqual(typed('empty', 'ignored'), { test: 'empty' })
    assert.deepEqual(typed('filled'), { test: 'filled' })
  })
})

describe('the grid', () => {
  test('a filtered grid is as tall as the rows it shows', () => {
    const s = samples()
    assert.equal(gridSize(s, 2).h, 2 + TABLE_ROW * 3)
    assert.equal(gridSize(s).h, 2 + TABLE_ROW * 6)
  })

  test('fitting a card makes room for the chips of the sheet shown', () => {
    const plain = tableFit({ table: { sheets: [samples()] } }).h
    assert.equal(tableFit({ table: { sheets: [samples({ sort: { column: 0 } })] } }).h, plain + TABLE_CHIPS)
    const behind = { sheets: [samples(), samples({ filters: [{ column: 2, test: 'empty' }] })] }
    assert.equal(tableFit({ table: behind }).h, tableFit({ table: { ...behind, at: 1 } }).h - TABLE_CHIPS)
  })
})
