/**
 * A table card column's count, sum, average, min and max over its shown rows. Sums and averages
 * are shown as the column shows its numbers, and left out when it shows dates, times or a format
 * that cannot be read back.
 */

import { cellText, type TableCell, type TableSheet } from '@/features/canvas/lib/cardTable'
import { blank, cellOf, numberOf } from '@/features/canvas/lib/tableQuery'

export interface ColumnStats {
  /** Filled cells. */
  count: number
  sum?: string
  average?: string
  min?: string
  max?: string
}

interface Format {
  before: string
  after: string
  percent: boolean
  decimals: number
  /** Whether thousands are grouped; null until a number of four digits or more shows it. */
  grouped: boolean | null
  /** Whether negatives are in brackets. */
  brackets: boolean
}

const NUMBER_PART = /(\d{1,3}(?:,\d{3})+|\d+)(?:\.(\d+))?|\.(\d+)/
const NOT_AFFIX = /[\d.,()%-]/
const MAX_DECIMALS = 10
const AVERAGE_DECIMALS = 2

/** The stats after the count, with their names. */
export const STATS: readonly (readonly [Exclude<keyof ColumnStats, 'count'>, string])[] = [
  ['sum', 'Sum'],
  ['average', 'Average'],
  ['min', 'Min'],
  ['max', 'Max'],
]

const dashed = (n: number, text: string): boolean => n === 0 && !/\d/.test(text)
const decimalsOf = (n: number): number =>
  /e/i.test(String(n)) ? MAX_DECIMALS : Math.min(MAX_DECIMALS, (String(n).split('.')[1] ?? '').length)

/** How `text` shows `value`, or null when it does not plainly show it. */
function formatOf(value: number, text: string): Format | null {
  const trimmed = text.trim()
  const brackets = trimmed.startsWith('(') && trimmed.endsWith(')')
  const inner = brackets ? trimmed.slice(1, -1) : trimmed
  const part = NUMBER_PART.exec(inner)
  if (!part) return null
  const before = inner.slice(0, part.index).replace('-', '').trimStart()
  let after = inner.slice(part.index + part[0].length).trimEnd()
  const percent = after.endsWith('%')
  if (percent) after = after.slice(0, -1)
  if (NOT_AFFIX.test(before + after)) return null
  const whole = part[1] ?? '0'
  const fraction = part[2] ?? part[3] ?? ''
  const shown = Number(`${whole.replace(/,/g, '')}.${fraction || '0'}`)
  const target = Math.abs(value) * (percent ? 100 : 1)
  if (Math.abs(shown - target) > 0.5 * 10 ** -fraction.length + 1e-9 * Math.max(1, target)) return null
  const digits = whole.replace(/,/g, '').length
  return {
    before,
    after,
    percent,
    decimals: Math.min(MAX_DECIMALS, fraction.length),
    grouped: digits > 3 ? whole.includes(',') : null,
    brackets: brackets && value < 0,
  }
}

/** One format from the column's, or null when they differ. */
function merged(was: Format | undefined, next: Format): Format | null {
  if (!was) return next
  if (was.before !== next.before || was.after !== next.after || was.percent !== next.percent) return null
  return {
    ...was,
    decimals: Math.max(was.decimals, next.decimals),
    grouped: was.grouped === false || next.grouped === false ? false : (was.grouped ?? next.grouped),
    brackets: was.brackets || next.brackets,
  }
}

function shownAs(format: Format, n: number): string {
  const scaled = format.percent ? n * 100 : n
  const digits = Math.abs(scaled).toLocaleString('en-GB', {
    minimumFractionDigits: format.decimals,
    maximumFractionDigits: format.decimals,
    useGrouping: format.grouped !== false,
  })
  const body = `${format.before}${digits}${format.after}${format.percent ? '%' : ''}`
  if (scaled >= 0 || /^[0.,]*$/.test(digits)) return body
  return format.brackets ? `(${body})` : `-${body}`
}

const plainly = (n: number, decimals: number): string => String(Number(n.toFixed(decimals)))

export function columnStats(sheet: TableSheet, column: number, order: readonly number[] | null): ColumnStats {
  let count = 0
  let numbers = 0
  let sum = 0
  let low = Infinity
  let high = -Infinity
  let min: TableCell = null
  let max: TableCell = null
  /** Undefined until a formatted number, null once they cannot be followed. */
  let format: Format | null | undefined
  let plainDecimals = 0
  const first = sheet.header ? 1 : 0
  const total = order ? order.length : sheet.rows.length - first
  for (let k = 0; k < total; k++) {
    const cell = cellOf(sheet, order ? order[k] : first + k, column)
    if (blank(cell)) continue
    count++
    const n = numberOf(cell)
    if (n === null) continue
    numbers++
    sum += n
    if (n < low) [low, min] = [n, cell]
    if (n > high) [high, max] = [n, cell]
    if (!Array.isArray(cell)) plainDecimals = Math.max(plainDecimals, decimalsOf(n))
    else if (format !== null && !dashed(n, cell[1])) {
      const own = formatOf(n, cell[1])
      format = own && merged(format, own)
    }
  }
  if (numbers === 0) return { count }
  const range = { min: cellText(min), max: cellText(max) }
  const average = sum / numbers
  if (format === null) return { count, ...range }
  if (format === undefined) {
    const sumText = plainly(sum, plainDecimals)
    return { count, sum: sumText, average: plainly(average, Math.max(plainDecimals, AVERAGE_DECIMALS)), ...range }
  }
  return { count, sum: shownAs(format, sum), average: shownAs(format, average), ...range }
}

export function statsText(label: string, stats: ColumnStats): string {
  const parts = [`count ${stats.count.toLocaleString('en-GB')}`]
  for (const [key, name] of STATS) {
    const value = stats[key]
    if (value !== undefined) parts.push(`${name.toLowerCase()} ${value}`)
  }
  return `${label}: ${parts.join(', ')}`
}
