import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type SyntheticEvent,
} from 'react'

import { MAX_FILTER_TEXT, type FilterRule, type TableSheet, type TableSort } from '@/features/canvas/lib/canvasTable'
import { columnKind, columnLabel, shownNumber, sortWords, typedRule } from '@/features/canvas/lib/tableQuery'

type Test = FilterRule['test']

const GROUPS: readonly { label: string; tests: readonly (readonly [Test, string])[] }[] = [
  {
    label: 'Text',
    tests: [
      ['contains', 'Contains'],
      ['is', 'Is exactly'],
    ],
  },
  {
    label: 'Numbers',
    tests: [
      ['=', 'Equals'],
      ['!=', 'Does not equal'],
      ['<', 'Less than'],
      ['<=', 'At most'],
      ['>', 'Greater than'],
      ['>=', 'At least'],
      ['between', 'Between'],
    ],
  },
  {
    label: 'Any',
    tests: [
      ['empty', 'Is empty'],
      ['filled', 'Is not empty'],
    ],
  },
]

const GAP = 4
const EDGE_GAP = 8
const TEXT_HINT = 'Type to search.'
const NUMBER_HINT = 'Type a number, or a value.'

const stop = (e: SyntheticEvent) => e.stopPropagation()

/** Keeps Tab within the menu, and its keys from the canvas. */
function keepKeys(e: ReactKeyboardEvent<HTMLElement>) {
  e.stopPropagation()
  if (e.key !== 'Tab') return
  const items = Array.from(e.currentTarget.querySelectorAll<HTMLElement>('button, select, input'))
  const end = e.shiftKey ? items[0] : items[items.length - 1]
  if (document.activeElement !== end) return
  e.preventDefault()
  ;(e.shiftKey ? items[items.length - 1] : items[0])?.focus()
}
const clamp = (n: number, lo: number, hi: number) => Math.min(Math.max(lo, hi), Math.max(lo, n))

function typedText(sheet: TableSheet, column: number): [string, string] {
  const filter = sheet.filters?.find((f) => f.column === column)
  const shown = (n: number) => shownNumber(sheet, column, n)
  if (!filter) return ['', '']
  switch (filter.test) {
    case 'empty':
    case 'filled':
      return ['', '']
    case 'contains':
    case 'is':
      return [filter.text, '']
    case 'between':
      return [shown(filter.value), shown(filter.to)]
    default:
      return [shown(filter.value), '']
  }
}

interface ColumnMenuProps {
  sheet: TableSheet
  column: number
  anchor: HTMLElement
  onSort: (sort: TableSort | null) => void
  onFilter: (rule: FilterRule | null) => void
  /** `refocus` gives focus back to the column's button. */
  onClose: (refocus: boolean) => void
}

export function ColumnMenu({ sheet, column, anchor, onSort, onFilter, onClose }: ColumnMenuProps) {
  const ref = useRef<HTMLDivElement>(null)
  const id = useId()
  const label = columnLabel(sheet, column)
  const kind = useMemo(() => columnKind(sheet, column), [sheet, column])
  const filter = sheet.filters?.find((f) => f.column === column)
  const [test, setTest] = useState<Test>(filter?.test ?? (kind === 'number' ? '=' : 'contains'))
  const [[value, to], setTyped] = useState(() => typedText(sheet, column))
  const [error, setError] = useState('')
  const wantsText = test === 'contains' || test === 'is'
  const wantsValue = test !== 'empty' && test !== 'filled'

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const box = anchor.getBoundingClientRect()
    const { width, height } = el.getBoundingClientRect()
    const below = box.bottom + GAP
    const top = below + height > window.innerHeight - EDGE_GAP ? box.top - GAP - height : below
    el.style.left = `${clamp(box.right - width, EDGE_GAP, window.innerWidth - width - EDGE_GAP)}px`
    el.style.top = `${clamp(top, EDGE_GAP, window.innerHeight - height - EDGE_GAP)}px`
  }, [anchor, test, error])

  useEffect(() => {
    ref.current?.querySelector('button')?.focus()
  }, [])

  useEffect(() => {
    const outside = (target: EventTarget | null) =>
      !(target instanceof Node && (ref.current?.contains(target) || anchor.contains(target)))
    const onDown = (e: PointerEvent) => {
      if (outside(e.target)) onClose(false)
    }
    const onWheel = (e: WheelEvent) => {
      if (outside(e.target)) onClose(false)
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.stopPropagation()
      onClose(true)
    }
    const onResize = () => onClose(false)
    window.addEventListener('pointerdown', onDown, true)
    window.addEventListener('wheel', onWheel, true)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('resize', onResize)
    return () => {
      window.removeEventListener('pointerdown', onDown, true)
      window.removeEventListener('wheel', onWheel, true)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('resize', onResize)
    }
  }, [anchor, onClose])

  const sortBy = (down: boolean, on: boolean) => {
    onSort(on ? null : down ? { column, down: true } : { column })
    onClose(true)
  }

  const apply = (e: FormEvent) => {
    e.preventDefault()
    const rule = typedRule(sheet, column, test, value, to)
    if (!rule) {
      setError(wantsText ? TEXT_HINT : NUMBER_HINT)
      return
    }
    onFilter(rule)
    onClose(true)
  }

  return (
    <div
      ref={ref}
      className="canvas-menu canvas-table-menu"
      role="dialog"
      aria-label={`Sort and filter ${label}`}
      onPointerDown={stop}
      onDoubleClick={stop}
      onContextMenu={stop}
      onCopy={stop}
      onCut={stop}
      onPaste={stop}
      onKeyDown={keepKeys}
    >
      {[false, true].map((down) => {
        const on = sheet.sort?.column === column && (sheet.sort.down === true) === down
        return (
          <button key={String(down)} type="button" aria-pressed={on} onClick={() => sortBy(down, on)}>
            Sort {sortWords(kind, down)}
            {on && (
              <svg className="canvas-menu-tick" viewBox="0 0 16 16" aria-hidden>
                <path d="M3.5 8.5l3 3 6-7" />
              </svg>
            )}
          </button>
        )
      })}
      <hr />
      <form className="canvas-table-filter" noValidate onSubmit={apply}>
        <label className="canvas-table-filter-label" htmlFor={`${id}-test`}>
          Show rows where {label}
        </label>
        <span className="canvas-table-select">
          <select
            id={`${id}-test`}
            className="canvas-table-field"
            value={test}
            onChange={(e) => {
              setTest(e.target.value as Test)
              setError('')
            }}
          >
            {GROUPS.map((group) => (
              <optgroup key={group.label} label={group.label}>
                {group.tests.map(([t, words]) => (
                  <option key={t} value={t}>
                    {words}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        </span>
        {wantsValue && (
          <input
            className="canvas-table-field"
            aria-label={test === 'between' ? 'From' : 'Value'}
            aria-invalid={error !== '' || undefined}
            aria-describedby={error ? `${id}-error` : undefined}
            maxLength={wantsText ? MAX_FILTER_TEXT : undefined}
            spellCheck={false}
            value={value}
            onChange={(e) => {
              setTyped([e.target.value, to])
              setError('')
            }}
          />
        )}
        {test === 'between' && (
          <input
            className="canvas-table-field"
            aria-label="To"
            aria-invalid={error !== '' || undefined}
            spellCheck={false}
            value={to}
            onChange={(e) => {
              setTyped([value, e.target.value])
              setError('')
            }}
          />
        )}
        {error && (
          <p id={`${id}-error`} className="canvas-table-filter-error" role="alert">
            {error}
          </p>
        )}
        <div className="canvas-table-filter-actions">
          {filter && (
            <button
              type="button"
              onClick={() => {
                onFilter(null)
                onClose(true)
              }}
            >
              Clear
            </button>
          )}
          <button type="submit" className="is-primary">
            Filter
          </button>
        </div>
      </form>
    </div>
  )
}
