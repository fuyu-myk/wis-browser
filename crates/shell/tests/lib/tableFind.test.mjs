// Find inside a table card (`features/canvas/lib/tableFind.ts`): the cells whose shown text holds
// the query, sheet by sheet, in the order the card shows its rows.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as find from '../../src/features/canvas/lib/tableFind.ts'

const sheet = (rows, extra = {}) => ({
  name: 'Sheet1',
  at: [0, 0],
  rows,
  size: [rows.length, Math.max(0, ...rows.map((r) => r.length))],
  ...extra,
})
const people = (extra = {}) =>
  sheet(
    [
      ['Name', 'City'],
      ['Ana', 'Paris'],
      ['Bob', 'Zürich'],
      ['Cy', 'paris'],
      [null, null],
    ],
    { header: true, ...extra },
  )
const places = () => sheet([['paris', 1], ['x', [0.5, '50%']], ['y']])
const table = (sheets, at) => ({ sheets, ...(at !== undefined && { at }) })
const search = (t, q) => find.findInTable(t, q, find.findCache())
const at = (cells) => cells.map((c) => `${c.sheet}:${c.row}:${c.column}`)

describe('what a table find matches', () => {
  test('cells holding the query, case and accents aside, header first then rows', () => {
    const found = search(table([people(), places()]), 'PAR')
    assert.deepEqual(at(found.cells), ['0:1:1', '0:3:1', '1:0:0'])
    assert.equal(found.hidden, 0)
    assert.equal(found.more, false)
    assert.deepEqual(at(search(table([people()]), 'zur').cells), ['0:2:1'])
    assert.deepEqual(at(search(table([people()]), 'city').cells), ['0:0:1'])
  })

  test('rows in the order the sort shows them', () => {
    const sorted = people({ sort: { column: 0, down: true } })
    assert.deepEqual(at(search(table([sorted]), 'a').cells), ['0:0:0', '0:3:1', '0:1:0', '0:1:1'])
  })

  test('rows the filters hide are skipped and counted', () => {
    const filtered = people({ filters: [{ column: 1, test: 'contains', text: 'par' }] })
    const found = search(table([filtered]), 'zur')
    assert.deepEqual(found.cells, [])
    assert.equal(found.hidden, 1)
    const b = search(table([filtered]), 'b')
    assert.deepEqual(b.cells, [])
    assert.equal(b.hidden, 1)
    const i = search(table([filtered]), 'i')
    assert.deepEqual(at(i.cells), ['0:0:1', '0:1:1', '0:3:1'])
    assert.equal(i.hidden, 1)
  })

  test('the text a cell shows, not its value', () => {
    assert.deepEqual(at(search(table([places()]), '50%').cells), ['0:1:1'])
    assert.deepEqual(search(table([places()]), '0.5').cells, [])
    assert.deepEqual(at(search(table([places()]), '1').cells), ['0:0:1'])
  })

  test('never across two cells', () => {
    assert.deepEqual(search(table([people()]), 'ana paris').cells, [])
    assert.deepEqual(search(table([people()]), 'anaparis').cells, [])
  })

  test('nothing for an empty query', () => {
    const spaced = table([sheet([['a   b']])])
    for (const q of ['', '   ']) assert.deepEqual(search(spaced, q), { cells: [], hidden: 0, more: false })
  })

  test('stops listing past the limit and says there were more', () => {
    const many = sheet(Array.from({ length: find.MAX_FOUND + 5 }, () => ['a']))
    const found = search(table([many]), 'a')
    assert.equal(found.cells.length, find.MAX_FOUND)
    assert.equal(found.more, true)
  })

  test('a sheet read once is searched again from the cache, and a changed sheet afresh', () => {
    const cache = find.findCache()
    const first = people()
    assert.deepEqual(at(find.findInTable(table([first]), 'ana', cache).cells), ['0:1:0'])
    assert.deepEqual(at(find.findInTable(table([first]), 'bob', cache).cells), ['0:2:0'])
    const changed = { ...first, rows: [...first.rows, ['Anabel', 'Rome']] }
    assert.deepEqual(at(find.findInTable(table([changed]), 'ana', cache).cells), ['0:1:0', '0:5:0'])
  })
})

describe('where a table find starts', () => {
  const cells = [
    { sheet: 0, row: 1, column: 0 },
    { sheet: 2, row: 4, column: 1 },
    { sheet: 2, row: 5, column: 0 },
  ]

  test('at the first match on the sheet shown or after it', () => {
    assert.equal(find.startAt(cells, 0), 0)
    assert.equal(find.startAt(cells, 1), 1)
    assert.equal(find.startAt(cells, 2), 1)
  })

  test('back at the first sheet when none come after', () => {
    assert.equal(find.startAt(cells, 3), 0)
    assert.equal(find.startAt([], 1), 0)
  })
})
