import { useCallback, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type SyntheticEvent } from 'react'
import { createPortal } from 'react-dom'

import {
  cellText,
  columnName,
  gridSize,
  isNumberCell,
  numbersWidth,
  sheetName,
  shownSheet,
  TABLE_ROW,
  widthsOf,
  type CardTable,
  type FilterRule,
  type TableCell,
  type TableSheet,
  type TableSort,
} from '@/features/canvas/lib/canvasTable'
import { cellKey, type CellAt, type CellFinds } from '@/features/canvas/lib/tableFind'
import { columnLabel, filterLabel, rowOrder, sortLabel } from '@/features/canvas/lib/tableQuery'
import { revealCell } from '@/features/canvas/lib/tableScroll'
import { columnStats, STATS, statsText } from '@/features/canvas/lib/tableStats'
import { announce } from '@/lib/announce'
import { cx } from '@/lib/cx'

import { ColumnMenu } from '@/features/canvas/components/TableColumnMenu'

const OVERSCAN = 6
const OVERSCAN_COLUMNS = 1

const stop = (e: SyntheticEvent) => e.stopPropagation()
const count = (n: number) => n.toLocaleString('en-GB')

/** The rows a sheet shows below its header, and how many it had or, filtered, has. */
function rowsLabel(sheet: TableSheet, order: readonly number[] | null): string {
  const header = sheet.header ? 1 : 0
  const kept = sheet.rows.length - header
  const total = order && sheet.filters?.length ? kept : sheet.size[0] - header
  const shown = order && sheet.filters?.length ? order.length : kept
  const noun = total === 1 ? 'row' : 'rows'
  return shown < total ? `${count(shown)} of ${count(total)} ${noun}` : `${count(shown)} ${noun}`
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

/** A cell find matched, and whether it is the match shown. */
type FoundMark = '' | 'current' | undefined

interface CellProps {
  cell: TableCell
  column: number
  left: number
  width: number
  end: boolean
  selected: boolean
  found: FoundMark
}

function Cell({ cell, column, left, width, end, selected, found }: CellProps) {
  return (
    <span
      role="gridcell"
      aria-colindex={column + 1}
      className={cx('canvas-table-cell', { 'is-number': isNumberCell(cell), 'is-end': end, 'is-selected': selected })}
      data-found={found}
      style={{ left, width }}
    >
      {cellText(cell)}
    </span>
  )
}

type OpenMenu = (column: number, button: HTMLButtonElement) => void

interface HeadProps extends Omit<CellProps, 'cell'> {
  sheet: TableSheet
  filtered: boolean
  open: boolean
  onMenu: OpenMenu
  onSelect: (column: number) => void
}

/** A column's label or letter, which selects it, with the button for its sort and filter. */
function Head({ sheet, column, left, width, end, selected, found, filtered, open, onMenu, onSelect }: HeadProps) {
  const label = sheet.header ? (sheet.rows[0][column] ?? null) : null
  const name = columnLabel(sheet, column)
  const sorted = sheet.sort?.column === column ? (sheet.sort.down ? 'descending' : 'ascending') : undefined
  return (
    <span
      role="columnheader"
      aria-colindex={column + 1}
      aria-sort={sorted}
      className={cx('canvas-table-cell', {
        'is-letter': !sheet.header,
        'is-number': isNumberCell(label),
        'is-end': end,
        'is-active': sorted !== undefined || filtered,
        'is-selected': selected,
      })}
      data-found={found}
      style={{ left, width }}
    >
      <button
        type="button"
        className="canvas-table-label"
        aria-label={`Select column ${name}`}
        aria-pressed={selected}
        onPointerDown={stop}
        onDoubleClick={stop}
        onClick={() => onSelect(column)}
      >
        {sheet.header ? cellText(label) : columnName(sheet.at[1] + column)}
      </button>
      <button
        type="button"
        className="canvas-table-column-button"
        aria-label={`Sort and filter ${name}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        onPointerDown={stop}
        onDoubleClick={stop}
        onClick={(e) => onMenu(column, e.currentTarget)}
      >
        <svg viewBox="0 0 12 12" aria-hidden>
          {sorted === 'ascending' && <path d="M6 9.5v-7M3.5 5 6 2.5 8.5 5" />}
          {sorted === 'descending' && <path d="M6 2.5v7M3.5 7 6 9.5 8.5 7" />}
          {!sorted && !filtered && <path d="M3 4.5l3 3 3-3" />}
        </svg>
        {filtered && (
          <svg viewBox="0 0 12 12" aria-hidden>
            <path d="M2 2.5h8L7 6.2v3.3L5 8.5V6.2z" />
          </svg>
        )}
      </button>
    </span>
  )
}

interface SheetGridProps {
  sheet: TableSheet
  /** The rows shown, by index in `sheet.rows`; null for all as they are. */
  order: readonly number[] | null
  label: string
  /** The column whose menu is open. */
  open: number | null
  selected: number | null
  /** The cells find matched on this sheet, by `cellKey`. */
  marks: ReadonlySet<number> | null
  current: CellAt | null
  /** Counts each go to a match, which scrolls it into view. */
  seq: number
  onMenu: OpenMenu
  onSelect: (column: number) => void
}

/** One sheet's cells, drawing only the rows and columns in view. */
function SheetGrid({ sheet, order, label, open, selected, marks, current, seq, onMenu, onSelect }: SheetGridProps) {
  const body = useRef<HTMLDivElement>(null)
  const across = useRef<HTMLDivElement>(null)
  const down = useRef<HTMLDivElement>(null)
  const [view, setView] = useState<View>({ top: 0, left: 0, width: 0, height: 0 })
  const header = sheet.header ? 1 : 0
  const rows = order ? order.length : sheet.rows.length - header
  const none = order !== null && rows === 0
  const widths = useMemo(() => widthsOf(sheet), [sheet])
  const size = useMemo(() => gridSize(sheet, none ? 1 : rows), [sheet, none, rows])
  const filtered = useMemo(() => new Set(sheet.filters?.map((f) => f.column)), [sheet])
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

  useLayoutEffect(() => {
    const el = body.current
    if (!el || !current) return
    const r = current.row < header ? -1 : order ? order.indexOf(current.row) : current.row - header
    const y = r < 0 ? el.scrollTop : r * TABLE_ROW
    el.scrollTo(revealCell(el, { x: starts[current.column], y, w: widths[current.column], h: r < 0 ? 0 : TABLE_ROW }))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seq])
  const foundAt = (row: number, column: number): FoundMark =>
    !marks?.has(cellKey(row, column)) ? undefined : current?.row === row && current.column === column ? 'current' : ''

  const total = starts[widths.length]
  const firstRow = Math.max(0, Math.floor(view.top / TABLE_ROW) - OVERSCAN)
  const lastRow = Math.min(rows, Math.ceil((view.top + view.height) / TABLE_ROW) + OVERSCAN)
  const firstColumn = Math.max(0, after(starts, view.left) - 1 - OVERSCAN_COLUMNS)
  const lastColumn = Math.min(widths.length, after(starts, view.left + view.width) + OVERSCAN_COLUMNS)
  const columns = Array.from({ length: Math.max(0, lastColumn - firstColumn) }, (_, i) => firstColumn + i)
  const shown = Array.from({ length: Math.max(0, lastRow - firstRow) }, (_, i) => firstRow + i)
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
          {columns.map((c) => (
            <Head
              key={c}
              sheet={sheet}
              column={c}
              left={starts[c]}
              width={widths[c]}
              end={c === endColumn}
              selected={selected === c}
              found={sheet.header ? foundAt(0, c) : undefined}
              filtered={filtered.has(c)}
              open={open === c}
              onMenu={onMenu}
              onSelect={onSelect}
            />
          ))}
        </div>
      </div>
      <div className="canvas-table-numbers" aria-hidden>
        <div ref={down} className="canvas-table-strip" style={{ height: rows * TABLE_ROW, transform: `translateY(${-view.top}px)` }}>
          {shown.map((r) => (
            <span key={r} className={cx('canvas-table-number', { 'is-end': r === rows - 1 })} style={{ top: r * TABLE_ROW }}>
              {sheet.at[0] + (order ? order[r] : header + r) + 1}
            </span>
          ))}
        </div>
      </div>
      <div ref={body} className="canvas-table-body">
        <div className="canvas-table-space" style={{ width: total, height: rows * TABLE_ROW }}>
          {none && <p className="canvas-table-none">No rows match.</p>}
          {shown.map((r) => {
            const index = order ? order[r] : header + r
            const row = sheet.rows[index]
            return (
              <div
                key={r}
                role="row"
                aria-rowindex={r + 2}
                className={cx('canvas-table-row', { 'is-end': r === rows - 1 })}
                style={{ top: r * TABLE_ROW, width: total }}
              >
                {columns.map((c) => (
                  <Cell
                    key={c}
                    cell={row[c] ?? null}
                    column={c}
                    left={starts[c]}
                    width={widths[c]}
                    end={c === endColumn}
                    selected={selected === c}
                    found={foundAt(index, c)}
                  />
                ))}
              </div>
            )
          })}
        </div>
      </div>
    </div>
  )
}

interface ChipProps {
  text: string
  clear: string
  onClear: () => void
}

function Chip({ text, clear, onClear }: ChipProps) {
  return (
    <span className="canvas-table-chip" title={text}>
      <span className="canvas-table-chip-text">{text}</span>
      <button type="button" aria-label={clear} onPointerDown={stop} onDoubleClick={stop} onClick={onClear}>
        <svg viewBox="0 0 12 12" aria-hidden>
          <path d="M3.5 3.5l5 5M8.5 3.5l-5 5" />
        </svg>
      </button>
    </span>
  )
}

interface ChipsProps {
  sheet: TableSheet
  onSort: (sort: TableSort | null) => void
  onFilter: (column: number, rule: FilterRule | null) => void
}

function Chips({ sheet, onSort, onFilter }: ChipsProps) {
  const sorted = useMemo(() => sheet.sort && sortLabel(sheet, sheet.sort), [sheet])
  const filters = useMemo(
    () => sheet.filters?.map((f) => ({ column: f.column, text: filterLabel(sheet, f), name: columnLabel(sheet, f.column) })) ?? [],
    [sheet],
  )
  if (!sorted && filters.length === 0) return null
  return (
    <div className="canvas-table-chips" role="group" aria-label="Sort and filters">
      {sorted && <Chip text={sorted} clear="Clear the sort" onClear={() => onSort(null)} />}
      {filters.map((f) => (
        <Chip key={f.column} text={f.text} clear={`Clear the filter on ${f.name}`} onClear={() => onFilter(f.column, null)} />
      ))}
    </div>
  )
}

interface StatsProps {
  sheet: TableSheet
  column: number
  order: readonly number[] | null
}

/** The selected column's count, sum, average, min and max over the rows shown. */
function Stats({ sheet, column, order }: StatsProps) {
  const stats = useMemo(() => columnStats(sheet, column, order), [sheet, column, order])
  return (
    <div className="canvas-table-stats" role="group" aria-label={`Summary of ${columnLabel(sheet, column)}`}>
      <span className="canvas-table-stat">
        <span className="canvas-table-stat-name">Count</span> {count(stats.count)}
      </span>
      {STATS.map(([key, name]) => {
        const value = stats[key]
        return (
          value !== undefined && (
            <span key={key} className="canvas-table-stat">
              <span className="canvas-table-stat-name">{name}</span> {value}
            </span>
          )
        )
      })}
    </div>
  )
}

interface ColumnAt {
  sheet: number
  column: number
}

interface MenuAt extends ColumnAt {
  button: HTMLButtonElement
}

interface TableViewProps {
  name: string
  table: CardTable
  onSheet: (at: number) => void
  onSort: (at: number, sort: TableSort | null) => void
  onFilter: (at: number, column: number, rule: FilterRule | null) => void
  found?: CellFinds
}

/** A table card's face: its name, the shown sheet's sort and filters, cells and selected column's stats, and tabs for its other sheets. */
export function TableView({ name, table, onSheet, onSort, onFilter, found }: TableViewProps) {
  const at = shownSheet(table)
  const sheet = table.sheets[at]
  const order = useMemo(() => rowOrder(sheet), [sheet])
  const cells = found?.cells
  const marks = useMemo(() => {
    if (!cells) return null
    const keys = new Set<number>()
    for (const c of cells) if (c.sheet === at) keys.add(cellKey(c.row, c.column))
    return keys
  }, [cells, at])
  const current = found?.current?.sheet === at ? found.current : null
  const [menu, setMenu] = useState<MenuAt | null>(null)
  if (menu && menu.sheet !== at) setMenu(null)
  const open = menu?.sheet === at ? menu : null
  const [chosen, setChosen] = useState<ColumnAt | null>(null)
  if (chosen && chosen.sheet !== at) setChosen(null)
  const selected = chosen?.sheet === at ? chosen.column : null
  const onSelect = useCallback(
    (column: number) => {
      if (selected === column) {
        setChosen(null)
        return
      }
      setChosen({ sheet: at, column })
      announce(statsText(columnLabel(sheet, column), columnStats(sheet, column, order)))
    },
    [at, selected, sheet, order],
  )
  const onMenu = useCallback<OpenMenu>(
    (column, button) => setMenu((was) => (was?.sheet === at && was.column === column ? null : { sheet: at, column, button })),
    [at],
  )
  const close = useCallback(
    (refocus: boolean) => {
      if (refocus && open?.button.isConnected) open.button.focus()
      setMenu(null)
    },
    [open],
  )
  const sortShown = useCallback((sort: TableSort | null) => onSort(at, sort), [onSort, at])
  const filterShown = useCallback((column: number, rule: FilterRule | null) => onFilter(at, column, rule), [onFilter, at])
  return (
    <div className="canvas-table">
      <div className="canvas-table-head">
        <span className="canvas-table-name">{name}</span>
        <span className="canvas-table-count">{rowsLabel(sheet, order)}</span>
      </div>
      <Chips sheet={sheet} onSort={sortShown} onFilter={filterShown} />
      <SheetGrid
        key={at}
        sheet={sheet}
        order={order}
        label={table.sheets.length > 1 ? `${name}, ${sheetName(sheet, at)}` : name}
        open={open?.column ?? null}
        selected={selected}
        marks={marks}
        current={current}
        seq={found?.seq ?? 0}
        onMenu={onMenu}
        onSelect={onSelect}
      />
      {selected !== null && <Stats sheet={sheet} column={selected} order={order} />}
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
      {open &&
        createPortal(
          <ColumnMenu
            key={open.column}
            sheet={sheet}
            column={open.column}
            anchor={open.button}
            onSort={sortShown}
            onFilter={(rule) => filterShown(open.column, rule)}
            onClose={close}
          />,
          document.body,
        )}
    </div>
  )
}
