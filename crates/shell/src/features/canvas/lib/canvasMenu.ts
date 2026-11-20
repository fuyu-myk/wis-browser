/** What the canvas's right-click menu offers, as the canvas stands and for the card it opened on. */

import { canGroup, canUngroup, type CanvasCard, type CanvasDoc } from '@/features/canvas/lib/canvas'
import { DeckUnit } from '@/features/canvas/lib/canvasDeck'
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

export interface CanvasCommands {
  newCard: (at: Point) => void
  newHtmlCard: (at: Point) => void
  addImage: (at: Point) => void
  copy: () => void
  duplicate: () => void
  newFrame: (at: Point) => void
  editCard: (id: string) => void
  extractPage: (id: string, place?: { slide?: number; at?: Point }) => void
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

/** The card the menu opened on, for what it offers of its own. */
export interface MenuCard {
  id: string
  kind?: CanvasCard['kind']
  unit?: 'Slide' | 'Page'
}

export const menuCard = (card: CanvasCard): MenuCard => ({ id: card.id, kind: card.kind, unit: card.deck && DeckUnit(card.deck) })

const hint = (accel: string) => ({
  shortcut: prettyAccelerator(localizeAccelerator(accel)),
  keys: accel.replace('Cmd', isMacOS() ? 'Meta' : 'Control'),
})

export function canvasMenuItems(
  at: Point,
  can: MenuState,
  commands: CanvasCommands,
  card?: MenuCard,
): MenuItem[] {
  const own: MenuItem[] =
    card?.kind === 'html'
      ? [{ label: 'Edit HTML', run: () => commands.editCard(card.id) }]
      : card?.kind === 'deck'
        ? [{ label: `Extract ${(card.unit ?? 'Slide').toLowerCase()}`, run: () => commands.extractPage(card.id) }]
        : []
  return [
    ...own,
    { label: 'New card', run: () => commands.newCard(at), divided: own.length > 0 },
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
