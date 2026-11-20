import { useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type SyntheticEvent } from 'react'

import {
  cellText,
  columnName,
  gridSize,
  isNumberCell,
  numbersWidth,
  shownSheet,
  TABLE_ROW,
  widthsOf,
  type CardTable,
  type TableCell,
  type TableSheet,
} from '@/features/canvas/lib/canvasTable'
import { cx } from '@/lib/cx'

const OVERSCAN = 6
const OVERSCAN_COLUMNS = 1

const stop = (e: SyntheticEvent) => e.stopPropagation()
const count = (n: number) => n.toLocaleString('en-GB')

/** The rows a sheet shows below its header, and how many it had. */
function rowsLabel(sheet: TableSheet): string {
  const header = sheet.header ? 1 : 0
  const kept = sheet.rows.length - header
  const total = sheet.size[0] - header
  const noun = total === 1 ? 'row' : 'rows'
  return kept < total ? `${count(kept)} of ${count(total)} ${noun}` : `${count(kept)} ${noun}`
}

/** The first index whose start is past `x`. */
function after(starts: readonly number[], x: number): number {
  let lo = 0
  let hi = starts.length
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if (starts[mid] <= x) lo = mid + 1
    else hi = mid
  }
  return lo
}

interface View {
  top: number
  left: number
  width: number
  height: number
}

const sameView = (a: View, b: View) =>
  a.top === b.top && a.left === b.left && a.width === b.width && a.height === b.height

interface CellProps {
  cell: TableCell
  column: number
  left: number
  width: number
  end: boolean
  head?: boolean
}

function Cell({ cell, column, left, width, end, head }: CellProps) {
  return (
    <span
      role={head ? 'columnheader' : 'gridcell'}
      aria-colindex={column + 1}
      className={cx('canvas-table-cell', { 'is-number': isNumberCell(cell), 'is-end': end })}
      style={{ left, width }}
    >
      {cellText(cell)}
    </span>
  )
}

/** One sheet's cells, drawing only the rows and columns in view. */
function SheetGrid({ sheet, label }: { sheet: TableSheet; label: string }) {
  const body = useRef<HTMLDivElement>(null)
  const across = useRef<HTMLDivElement>(null)
  const down = useRef<HTMLDivElement>(null)
  const [view, setView] = useState<View>({ top: 0, left: 0, width: 0, height: 0 })
  const widths = useMemo(() => widthsOf(sheet), [sheet])
  const size = useMemo(() => gridSize(sheet), [sheet])
  const starts = useMemo(() => {
    const out = [0]
    for (const w of widths) out.push(out[out.length - 1] + w)
    return out
  }, [widths])

  useLayoutEffect(() => {
    const el = body.current
    if (!el) return
    const read = () => {
      const next = { top: el.scrollTop, left: el.scrollLeft, width: el.clientWidth, height: el.clientHeight }
      if (across.current) across.current.style.transform = `translateX(${-next.left}px)`
      if (down.current) down.current.style.transform = `translateY(${-next.top}px)`
      setView((was) => (sameView(was, next) ? was : next))
    }
    read()
    const sized = new ResizeObserver(read)
    sized.observe(el)
    el.addEventListener('scroll', read, { passive: true })
    return () => {
      sized.disconnect()
      el.removeEventListener('scroll', read)
    }
  }, [])

  const header = sheet.header ? 1 : 0
  const rows = sheet.rows.length - header
  const total = starts[widths.length]
  const firstRow = Math.max(0, Math.floor(view.top / TABLE_ROW) - OVERSCAN)
  const lastRow = Math.min(rows, Math.ceil((view.top + view.height) / TABLE_ROW) + OVERSCAN)
  const firstColumn = Math.max(0, after(starts, view.left) - 1 - OVERSCAN_COLUMNS)
  const lastColumn = Math.min(widths.length, after(starts, view.left + view.width) + OVERSCAN_COLUMNS)
  const columns = Array.from({ length: Math.max(0, lastColumn - firstColumn) }, (_, i) => firstColumn + i)
  const shown = Array.from({ length: Math.max(0, lastRow - firstRow) }, (_, i) => firstRow + i)
  const labels = sheet.rows[0] ?? []
  const endColumn = widths.length - 1

  return (
    <div
      className="canvas-table-grid"
      role="grid"
      aria-label={label}
      aria-rowcount={rows + 1}
      aria-colcount={widths.length}
      style={{ '--numbers': `${numbersWidth(sheet)}px`, width: size.w, height: size.h } as CSSProperties}
    >
      <div className="canvas-table-corner" aria-hidden />
      <div className="canvas-table-columns" role="row" aria-rowindex={1}>
        <div ref={across} className="canvas-table-strip" style={{ width: total, transform: `translateX(${-view.left}px)` }}>
          {columns.map((c) =>
            header ? (
              <Cell key={c} cell={labels[c] ?? null} column={c} left={starts[c]} width={widths[c]} end={c === endColumn} head />
            ) : (
              <span
                key={c}
                role="columnheader"
                aria-colindex={c + 1}
                className={cx('canvas-table-cell is-letter', { 'is-end': c === endColumn })}
                style={{ left: starts[c], width: widths[c] }}
              >
                {columnName(sheet.at[1] + c)}
              </span>
            ),
          )}
        </div>
      </div>
      <div className="canvas-table-numbers" aria-hidden>
        <div ref={down} className="canvas-table-strip" style={{ height: rows * TABLE_ROW, transform: `translateY(${-view.top}px)` }}>
          {shown.map((r) => (
            <span key={r} className={cx('canvas-table-number', { 'is-end': r === rows - 1 })} style={{ top: r * TABLE_ROW }}>
              {sheet.at[0] + header + r + 1}
            </span>
          ))}
        </div>
      </div>
      <div ref={body} className="canvas-table-body">
        <div className="canvas-table-space" style={{ width: total, height: rows * TABLE_ROW }}>
          {shown.map((r) => {
            const row = sheet.rows[header + r]
            return (
              <div
                key={r}
                role="row"
                aria-rowindex={r + 2}
                className={cx('canvas-table-row', { 'is-end': r === rows - 1 })}
                style={{ top: r * TABLE_ROW, width: total }}
              >
                {columns.map((c) => (
                  <Cell key={c} cell={row[c] ?? null} column={c} left={starts[c]} width={widths[c]} end={c === endColumn} />
                ))}
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}

interface TableViewProps {
  name: string
  table: CardTable
  onSheet: (at: number) => void
}

/** A table card's face: its name, the shown sheet's cells, and tabs for its other sheets. */
export function TableView({ name, table, onSheet }: TableViewProps) {
  const at = shownSheet(table)
  const sheet = table.sheets[at]
  const sheetName = (s: TableSheet, i: number) => s.name || `Sheet ${i + 1}`
  return (
    <div className={cx('canvas-table', { 'has-tabs': table.sheets.length > 1 })}>
      <div className="canvas-table-head">
        <span className="canvas-table-name">{name}</span>
        <span className="canvas-table-count">{rowsLabel(sheet)}</span>
      </div>
      <SheetGrid key={at} sheet={sheet} label={table.sheets.length > 1 ? `${name}, ${sheetName(sheet, at)}` : name} />
      {table.sheets.length > 1 && (
        <div className="canvas-table-tabs" role="group" aria-label="Sheets">
          {table.sheets.map((s, i) => (
            <button
              key={i}
              type="button"
              aria-current={i === at || undefined}
              className="canvas-table-tab"
              onPointerDown={stop}
              onDoubleClick={stop}
              onClick={() => onSheet(i)}
            >
              {sheetName(s, i)}
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
