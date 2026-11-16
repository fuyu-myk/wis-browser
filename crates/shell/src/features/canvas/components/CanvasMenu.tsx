import { Fragment, useEffect, useLayoutEffect, useRef } from 'react'

import { canGroup, canUngroup, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { cx } from '@/lib/cx'
import { localizeAccelerator, prettyAccelerator } from '@/lib/keybindings'
import { isMacOS } from '@/lib/platform'

export interface MenuItem {
  label: string
  run: () => void
  keys?: string
  shortcut?: string
  disabled?: boolean
  danger?: boolean
  divided?: boolean
  checked?: boolean
}

interface CanvasMenuProps {
  x: number
  y: number
  items: readonly MenuItem[]
  onClose: () => void
}

export interface CanvasCommands {
  newCard: (at: Point) => void
  newHtmlCard: (at: Point) => void
  addImage: (at: Point) => void
  copy: () => void
  duplicate: () => void
  newFrame: (at: Point) => void
  editCard: (id: string) => void
  group: () => void
  ungroup: () => void
  frameSelection: () => void
  collapse: () => void
  shrink: () => void
  fitAll: () => void
  zoomToFit: () => void
  zoomToSelection: () => void
  remove: () => void
}

/** What the menu can do for the canvas as it stands. */
export interface MenuState {
  /** Whether cards are selected or a frame is picked. */
  copy: boolean
  group: boolean
  ungroup: boolean
  frame: boolean
  remove: boolean
  fitAll: boolean
  /** Whether the canvas holds anything to zoom to. */
  content: boolean
  /** Whether cards are selected, and whether every one is collapsed. */
  cards: boolean
  restore: boolean
}

export function menuState(
  doc: CanvasDoc,
  selected: ReadonlySet<string>,
  picked: boolean,
  frame = false,
): MenuState {
  const chosen = doc.cards.filter((c) => selected.has(c.id))
  return {
    copy: selected.size > 0 || frame,
    group: canGroup(doc, selected),
    ungroup: canUngroup(doc, selected),
    frame: selected.size > 0,
    remove: selected.size > 0 || picked,
    fitAll: doc.fitAll === true,
    content: doc.cards.length > 0 || doc.frames.length > 0,
    cards: chosen.length > 0,
    restore: chosen.length > 0 && chosen.every((c) => c.collapsed),
  }
}

interface Point {
  x: number
  y: number
}

const EDGE_GAP = 8

const hint = (accel: string) => ({
  shortcut: prettyAccelerator(localizeAccelerator(accel)),
  keys: accel.replace('Cmd', isMacOS() ? 'Meta' : 'Control'),
})

export function canvasMenuItems(
  at: Point,
  can: MenuState,
  commands: CanvasCommands,
  html?: string,
): MenuItem[] {
  return [
    ...(html ? [{ label: 'Edit HTML', run: () => commands.editCard(html), divided: false }] : []),
    { label: 'New card', run: () => commands.newCard(at), divided: html !== undefined },
    { label: 'New HTML card', run: () => commands.newHtmlCard(at) },
    { label: 'Add image or file…', run: () => commands.addImage(at) },
    { label: 'New frame', run: () => commands.newFrame(at) },
    { label: 'Copy', ...hint('Cmd+C'), disabled: !can.copy, run: commands.copy, divided: true },
    { label: 'Duplicate', ...hint('Cmd+D'), disabled: !can.copy, run: commands.duplicate },
    { label: 'Group', ...hint('Cmd+G'), disabled: !can.group, run: commands.group, divided: true },
    { label: 'Ungroup', ...hint('Cmd+Shift+G'), disabled: !can.ungroup, run: commands.ungroup },
    { label: 'Frame selection', ...hint('Cmd+Alt+G'), disabled: !can.frame, run: commands.frameSelection },
    { label: can.restore ? 'Restore' : 'Collapse', disabled: !can.cards, run: commands.collapse, divided: true },
    { label: 'Shrink to square', disabled: !can.cards || can.restore, run: commands.shrink },
    { label: 'Fit all to content', checked: can.fitAll, run: commands.fitAll, divided: true },
    { label: 'Zoom to fit', ...hint('Shift+1'), disabled: !can.content, run: commands.zoomToFit, divided: true },
    { label: 'Zoom to selection', ...hint('Shift+2'), disabled: !can.remove, run: commands.zoomToSelection },
    { label: 'Delete', ...hint('Backspace'), disabled: !can.remove, danger: true, divided: true, run: commands.remove },
  ]
}

export function CanvasMenu({ x, y, items, onClose }: CanvasMenuProps) {
  const ref = useRef<HTMLDivElement>(null)

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const { width, height } = el.getBoundingClientRect()
    el.style.left = `${Math.max(EDGE_GAP, Math.min(x, window.innerWidth - width - EDGE_GAP))}px`
    el.style.top = `${Math.max(EDGE_GAP, Math.min(y, window.innerHeight - height - EDGE_GAP))}px`
  }, [x, y])

  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (!ref.current?.contains(e.target as Node)) onClose()
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.stopPropagation()
      onClose()
    }
    window.addEventListener('pointerdown', onDown, true)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('wheel', onClose, true)
    window.addEventListener('blur', onClose)
    return () => {
      window.removeEventListener('pointerdown', onDown, true)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('wheel', onClose, true)
      window.removeEventListener('blur', onClose)
    }
  }, [onClose])

  return (
    <div
      ref={ref}
      className="canvas-menu canvas-context-menu"
      role="menu"
      style={{ left: x, top: y }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {items.map((item) => (
        <Fragment key={item.label}>
          {item.divided && <hr />}
          <button
            type="button"
            role={item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
            aria-checked={item.checked}
            className={cx({ 'is-danger': item.danger })}
            disabled={item.disabled}
            aria-keyshortcuts={item.keys}
            onClick={() => {
              onClose()
              item.run()
            }}
          >
            {item.label}
            {item.shortcut && <kbd>{item.shortcut}</kbd>}
            {item.checked && (
              <svg className="canvas-menu-tick" viewBox="0 0 16 16" aria-hidden>
                <path d="M3.5 8.5l3 3 6-7" />
              </svg>
            )}
          </button>
        </Fragment>
      ))}
    </div>
  )
}
