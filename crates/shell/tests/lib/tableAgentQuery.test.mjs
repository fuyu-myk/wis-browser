// The canvas agent querying a table card (`features/canvas/lib/tableAgent.ts`): filters, a sort,
// column stats and groups on the engine the card's own sort, filters and stats footer use.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import * as agent from '../../src/features/canvas/lib/canvasAgent.ts'

const sheet = (name, rows, extra = {}) => ({
  name,
  at: [0, 0],
  rows,
  size: [rows.length, Math.max(0, ...rows.map((r) => r.length))],
  ...extra,
})
const tableCard = (sheets, extra = {}) => ({
  id: 't',
  x: 0,
  y: 0,
  w: 600,
  h: 400,
  kind: 'table',
  text: 'Dilutions',
  table: { sheets, kind: 'xlsx', ...extra },
})
const doc = (cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })
const ctx = (over = {}) => ({ selection: [], view: { x: 0, y: 0, w: 1200, h: 800 }, heightOf: () => 60, ...over })
const call = (name, args) => ({ id: 'c1', name, arguments: JSON.stringify(args) })
const query = (d, args) => agent.runCanvasTool(d, call('query_table', { id: 't', ...args }), ctx())
const result = (d, args) => JSON.parse(query(d, args).result)
const numbers = (read) => read.rows.map(([row]) => row)

const sales = (extra = {}) =>
  sheet(
    'Sales',
    [
      ['Sample', 'Group', 'Total', 'When'],
      ['CNI', 'a', [1200, '£1,200.00'], [46028, '2026-01-06']],
      ['W', 'b', [300.5, '£300.50'], [46027, '2026-01-05']],
      ['X', 'A', [-12, '-£12.00'], null],
      ['Y', null, [50, '£50.00'], [46030, '2026-01-08']],
      [],
    ],
    { header: true, ...extra },
  )
const salesDoc = (extra) => doc([tableCard([sales(extra)])])
const long = (n) => sheet('Long', Array.from({ length: n }, (_, i) => [`row ${i}`, i, 'x'.repeat(20)]))

describe('querying a table', () => {
  test('filters and sorts its rows, listed in order by the numbers the card shows', () => {
    const d = salesDoc()
    const down = query(d, { filters: [{ column: 'Total', test: '>', value: 100 }], sort: { column: 'C', down: true } })
    const read = JSON.parse(down.result)
    assert.equal(read.name, 'Sales')
    assert.deepEqual(read.header, ['Sample', 'Group', 'Total', 'When'])
    assert.equal(read.matching, 2)
    assert.deepEqual(read.rows, [
      [2, ['CNI', 'a', [1200, '£1,200.00'], [46028, '2026-01-06']]],
      [3, ['W', 'b', [300.5, '£300.50'], [46027, '2026-01-05']]],
    ])
    assert.equal(read.more_rows, undefined)
    assert.equal(down.summary, 'Queried “Dilutions”')
    assert.deepEqual(down.details, ['Total > 100', 'Sorted by Total, largest first'])
    assert.deepEqual(numbers(result(d, { sort: { column: 'Total' } })), [4, 5, 3, 2])
  })

  test('empty rows are left out, and no query at all lists every row', () => {
    const read = result(salesDoc(), {})
    assert.equal(read.matching, 4)
    assert.deepEqual(numbers(read), [2, 3, 4, 5])
  })

  test('columns go by letter or header text, from the sheet’s own first column', () => {
    const d = doc([tableCard([{ ...sales(), at: [4, 2] }])])
    assert.deepEqual(numbers(result(d, { filters: [{ column: 'E', test: '<', value: 0 }] })), [8])
    assert.deepEqual(numbers(result(d, { filters: [{ column: ' total ', test: '<', value: 0 }] })), [8])
    assert.match(query(d, { filters: [{ column: 'A', test: '<', value: 0 }] }).result, /^Error: .*C to F/)
  })

  test('each test the card’s filters have, and numbers given as a cell shows them', () => {
    const d = salesDoc()
    const rows = (...filters) => numbers(result(d, { filters }))
    assert.deepEqual(rows({ column: 'A', test: 'contains', text: 'n' }), [2])
    assert.deepEqual(rows({ column: 'A', test: 'is', text: ' w ' }), [3])
    assert.deepEqual(rows({ column: 'C', test: 'between', value: 60, to: -20 }), [4, 5])
    assert.deepEqual(rows({ column: 'D', test: 'empty' }), [4])
    assert.deepEqual(rows({ column: 'B', test: 'filled' }), [2, 3, 4])
    assert.deepEqual(rows({ column: 'C', test: '!=', value: 50 }), [2, 3, 4])
    assert.deepEqual(rows({ column: 'C', test: '>=', value: '£300.50' }), [2, 3])
    assert.deepEqual(rows({ column: 'D', test: '<=', value: '2026-01-06' }), [2, 3])
    assert.deepEqual(rows({ column: 'C', test: '>=', value: 0 }, { column: 'C', test: '<=', value: 400 }), [3, 5])
  })

  test('stats follow the column’s format over the rows that match, and rows are then listed only when asked', () => {
    const d = salesDoc()
    const read = result(d, { stats: ['Total', 'D', 'A'] })
    assert.equal(read.rows, undefined)
    assert.deepEqual(read.stats, {
      C: { count: 4, sum: '£1,538.50', average: '£384.63', min: '-£12.00', max: '£1,200.00' },
      D: { count: 3, min: '2026-01-05', max: '2026-01-08' },
      A: { count: 4 },
    })
    const top = result(d, {
      stats: ['C'],
      filters: [{ column: 'C', test: '>', value: 0 }],
      sort: { column: 'C', down: true },
      limit: 1,
    })
    assert.deepEqual(top.stats.C.sum, '£1,550.50')
    assert.deepEqual(numbers(top), [2])
    assert.equal(top.more_rows, 2)
  })

  test('grouping by a column gives each group’s rows and stats, in the order first met, case folded', () => {
    const d = salesDoc()
    const args = { group_by: 'Group', stats: ['Total'] }
    const read = result(d, args)
    assert.equal(read.rows, undefined)
    const one = (amount) => ({ C: { count: 1, sum: amount, average: amount, min: amount, max: amount } })
    assert.deepEqual(read.groups, [
      {
        value: 'a',
        rows: 2,
        stats: { C: { count: 2, sum: '£1,188.00', average: '£594.00', min: '-£12.00', max: '£1,200.00' } },
      },
      { value: 'b', rows: 1, stats: one('£300.50') },
      { value: null, rows: 1, stats: one('£50.00') },
    ])
    const sorted = result(d, { group_by: 'B', sort: { column: 'C' } })
    assert.deepEqual(sorted.groups, [
      { value: 'A', rows: 2 },
      { value: null, rows: 1 },
      { value: 'b', rows: 1 },
    ])
    assert.deepEqual(query(d, args).details, ['Grouped by Group'])
  })

  test('limit caps the rows or groups listed, and what is left is counted', () => {
    const d = salesDoc()
    const two = result(d, { limit: 2 })
    assert.deepEqual(numbers(two), [2, 3])
    assert.equal(two.more_rows, 2)
    const none = result(d, { limit: 0 })
    assert.deepEqual(none.rows, [])
    assert.equal(none.more_rows, 4)
    const group = result(d, { group_by: 'B', limit: 1 })
    assert.deepEqual(group.groups, [{ value: 'a', rows: 2 }])
    assert.equal(group.more_groups, 2)
  })

  test('a long answer is cut to one read', () => {
    const d = doc([tableCard([long(5000)])])
    const read = result(d, { sort: { column: 'B', down: true } })
    const listed = read.rows.length
    assert.ok(listed > 100 && listed < 5000, `${listed}`)
    assert.equal(read.rows[0][0], 5000)
    assert.equal(read.more_rows, 5000 - listed)
    assert.ok(JSON.stringify(read).length <= 30_500, `${JSON.stringify(read).length}`)
    const groups = result(d, { group_by: 'A', stats: ['B'] })
    assert.ok(groups.groups.length > 50 && groups.groups.length < 5000, `${groups.groups.length}`)
    assert.equal(groups.more_groups, 5000 - groups.groups.length)
    assert.ok(JSON.stringify(groups).length <= 30_500, `${JSON.stringify(groups).length}`)
  })

  test('another sheet is queried by its number', () => {
    const d = doc([tableCard([sales(), long(3)])])
    const read = query(d, { sheet: 2, filters: [{ column: 'B', test: '>=', value: 1 }] })
    assert.deepEqual(numbers(JSON.parse(read.result)), [2, 3])
    assert.equal(read.summary, 'Queried “Dilutions”, Long')
  })

  test('a field given as null counts as left out', () => {
    const read = result(salesDoc(), { sheet: null, filters: null, sort: null, stats: null, group_by: null, limit: null })
    assert.deepEqual(numbers(read), [2, 3, 4, 5])
    const rows = agent.runCanvasTool(salesDoc(), call('read_rows', { id: 't', sheet: null }), ctx())
    assert.equal(JSON.parse(rows.result).name, 'Sales')
  })

  test('every test the tool declares is one a query takes', () => {
    const rust = readFileSync(new URL('../../../core/src/canvas/tools.rs', import.meta.url), 'utf8')
    const declared = rust.slice(rust.indexOf('"query_table",'))
    const offered = JSON.parse(`[${/"enum": \[([^\]]*)\]/.exec(declared)[1]}]`)
    assert.equal(offered.length, 11)
    for (const test of offered) {
      const filter = { column: 'C', test, text: 'a', value: 1, to: 2 }
      assert.doesNotMatch(query(salesDoc(), { filters: [filter] }).result, /^Error/, test)
    }
  })

  test('a query it cannot run says what is wrong', () => {
    const note = { id: 'n', x: 0, y: 0, w: 280, text: 'hi' }
    const d = doc([tableCard([sales()]), note])
    const bad = [
      { id: 'n' },
      { id: 'zz' },
      { sheet: 2 },
      { filters: [{ column: 'Z', test: '>', value: 1 }] },
      { filters: [{ column: 'Nope', test: '>', value: 1 }] },
      { filters: [{ column: 'A', test: 'like', text: 'x' }] },
      { filters: [{ column: 'C', test: '>', value: 'lots' }] },
      { filters: [{ column: 'C', test: 'between', value: 1 }] },
      { filters: [{ column: 'A', test: 'contains', text: '  ' }] },
      { filters: [{ column: 'A', test: 'contains' }] },
      { filters: { column: 'A', test: 'empty' } },
      { filters: Array.from({ length: 21 }, () => ({ column: 'A', test: 'filled' })) },
      { sort: { column: 'Q' } },
      { sort: 'C' },
      { stats: 'C' },
      { stats: ['C', 'Q'] },
      { group_by: 'Q' },
      { limit: -1 },
      { limit: 1.5 },
    ]
    for (const args of bad) {
      const out = agent.runCanvasTool(d, call('query_table', { id: 't', ...args }), ctx())
      assert.match(out.result, /^Error: /, JSON.stringify(args))
      assert.equal(out.summary, 'Couldn’t query the table', JSON.stringify(args))
    }
    assert.match(query(d, { sort: 'C' }).result, /sort is an object/)
  })
})

describe('the user’s sort and filters in the request', () => {
  const context = (extra) => agent.turnContext(salesDoc(extra), ctx({ selection: ['t'] }))

  test('a sorted and filtered sheet says so and lists the rows as the card shows them', () => {
    const said = context({ sort: { column: 2 }, filters: [{ column: 2, test: '>', value: 100 }] })
    assert.match(said, /The user has sorted it by Total, smallest first\./)
    assert.match(said, /The user has filtered it to Total > 100, so the card shows 2 of 5 rows\./)
    assert.match(said, /As query_table filters: \[\{"column":"C","test":">","value":100\}\]\n/)
    assert.match(said, /Its rows as the card shows them, by number:\n3: \["W".*\n2: \["CNI".*\n<\/card>/)
  })

  test('two filters are both named, and a sort alone keeps every row', () => {
    const filtered = context({
      filters: [
        { column: 2, test: '>', value: 0 },
        { column: 0, test: 'contains', text: 'w' },
      ],
    })
    assert.match(filtered, /filtered it to Total > 0 and Sample contains “w”, so the card shows 1 of 5 rows\./)
    assert.doesNotMatch(filtered, /sorted/)
    const sorted = context({ sort: { column: 2, down: true } })
    assert.match(sorted, /The user has sorted it by Total, largest first\.\nIts rows as the card shows them/)
    assert.doesNotMatch(sorted, /filtered/)
    assert.match(sorted, /\n2: \["CNI".*\n3: \["W".*\n5: \["Y".*\n4: \["X"/)
  })

  test('a long sorted sheet says how many shown rows are not listed', () => {
    const d = doc([tableCard([{ ...long(5000), sort: { column: 1, down: true } }])])
    const said = agent.turnContext(d, ctx({ selection: ['t'] }))
    assert.match(said, /\n5000: \["row 4999"/)
    assert.match(said, /\d+ more rows the card shows are not listed; query_table gives them\./)
    assert.ok(said.length < 4_500, `${said.length}`)
  })
})

test('the agent is told to query tables', () => {
  assert.match(agent.CANVAS_AGENT_PROMPT, /query_table/)
  assert.match(agent.CANVAS_AGENT_PROMPT, /sorted or filtered/)
})
