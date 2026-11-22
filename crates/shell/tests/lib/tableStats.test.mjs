// A table card column's count, sum, average, min and max over its shown rows
// (`features/canvas/lib/tableStats.ts`), shown as the column shows its numbers.

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { columnStats, statsText } from '../../src/features/canvas/lib/tableStats.ts'

const column = (cells, order = null) =>
  columnStats({ name: 'S', at: [0, 0], header: true, rows: [['Head'], ...cells.map((c) => [c])], size: [cells.length + 1, 1] }, 0, order)

describe('what a column adds up to', () => {
  test('count is of the filled cells, the rest of the numbers among them', () => {
    assert.deepEqual(column([12, 'n/a', null, '  ', 3.5, -1]), {
      count: 4,
      sum: '14.5',
      average: '4.83',
      min: '-1',
      max: '12',
    })
  })

  test('a column of text has only a count', () => {
    assert.deepEqual(column(['a', 'b', null]), { count: 2 })
  })

  test('plain numbers are shown as plainly as they are', () => {
    assert.deepEqual(column([0.1, 0.2]), { count: 2, sum: '0.3', average: '0.15', min: '0.1', max: '0.2' })
    assert.equal(column([1234567, 1]).sum, '1234568')
  })

  test('only the shown rows count, in any order', () => {
    assert.deepEqual(column([1, 2, 30, 4], [4, 2]), { count: 2, sum: '6', average: '3', min: '2', max: '4' })
    assert.deepEqual(column([1, 2], []), { count: 0 })
  })
})

describe('sums and averages follow the column’s format', () => {
  test('currency keeps its symbol, decimals and grouping', () => {
    assert.deepEqual(column([[1200, '£1,200.00'], [300.5, '£300.50'], [-12, '-£12.00']]), {
      count: 3,
      sum: '£1,488.50',
      average: '£496.17',
      min: '-£12.00',
      max: '£1,200.00',
    })
  })

  test('negatives in brackets stay in brackets', () => {
    const stats = column([[-12, '(£12.00)'], [3, '£3.00']])
    assert.equal(stats.sum, '(£9.00)')
    assert.equal(stats.average, '(£4.50)')
  })

  test('percentages stay percentages', () => {
    const stats = column([[0.025, '2.50%'], [0.1, '10.00%']])
    assert.equal(stats.sum, '12.50%')
    assert.equal(stats.average, '6.25%')
  })

  test('thousands are grouped unless the column shows them ungrouped', () => {
    assert.equal(column([[600, '£600.00'], [700, '£700.00']]).sum, '£1,300.00')
    assert.equal(column([[1234.5, '1234.50'], [10, '10.00']]).sum, '1244.50')
  })

  test('a zero shown as a dash, as accounts show it, fits any format', () => {
    assert.equal(column([[0, '£ -'], [5, '£5.00'], [2.5, '£2.50']]).sum, '£7.50')
    assert.equal(column([[0, '-'], [5, '5']]).average, '3')
  })

  test('a unit after the number is kept, and a plain number takes the column’s format', () => {
    assert.equal(column([[12, '12 kg'], [3, '3 kg']]).sum, '15 kg')
    assert.equal(column([[1200, '£1,200.00'], 300]).sum, '£1,500.00')
  })

  test('dates and times have no sum or average, only their earliest and latest', () => {
    assert.deepEqual(column([[46028, '2026-01-06'], [46027, '2026-01-05']]), {
      count: 2,
      min: '2026-01-05',
      max: '2026-01-06',
    })
    assert.equal(column([[0.5, '12:00:00'], [0.25, '6:00:00']]).sum, undefined)
    assert.equal(column([[46027, 'Jan 5'], [46028, 'Jan 6']]).sum, undefined)
  })

  test('a format that does not show the value, or two formats, have none either', () => {
    assert.equal(column([[1234, '1K'], [2000, '2K']]).sum, undefined)
    assert.equal(column([[0.5, '1/2'], [0.5, '1/2']]).sum, undefined)
    assert.equal(column([[1, '£1.00'], [2, '$2.00']]).sum, undefined)
    assert.equal(column([[1, '£1.00'], [0.5, '50%']]).average, undefined)
  })
})

test('the stats read as one sentence', () => {
  assert.equal(
    statsText('Total', { count: 1234, sum: '£1.00', average: '£1.00', min: '£1.00', max: '£1.00' }),
    'Total: count 1,234, sum £1.00, average £1.00, min £1.00, max £1.00',
  )
  assert.equal(statsText('Notes', { count: 2 }), 'Notes: count 2')
})
