import { useEffect, useRef } from 'react'

import type { PageKey } from '@/features/canvas/components/cardKeys'
import { control, keyButton, presenting, slideTextSelected, typing } from '@/features/canvas/components/dom'
import type { Way } from '@/features/canvas/lib/canvasMindMap'

const WAYS = new Map<string, Way>([
  ['ArrowLeft', 'left'],
  ['ArrowRight', 'right'],
  ['ArrowUp', 'up'],
  ['ArrowDown', 'down'],
])
const PAGE_KEYS: ReadonlySet<string> = new Set<PageKey>(['PageUp', 'PageDown', 'Home', 'End'])

/** What the canvas shortcuts do; read fresh on every key. */
export interface CanvasKeyActions {
  /** Whether cards are selected, and whether a frame or arrow is picked. */
  selecting: () => boolean
  picking: () => boolean
  /** Space held down pans with a drag. */
  hold: (on: boolean) => void
  clear: () => void
  remove: () => void
  canDuplicate: () => boolean
  duplicate: () => void
  group: () => void
  ungroup: () => void
  frameSelection: () => void
  selectAll: () => void
  find: () => void
  /** Tab or Enter on one selected card; whether it took the key. */
  branch: (way: 'child' | 'sibling') => boolean
  /** An arrow key on one selected card; whether it took the key. */
  step: (way: Way) => boolean
  /** Page Up, Page Down, Home or End on one selected card; whether it took the key. */
  page: (key: PageKey) => boolean
  zoomToFit: () => void
  zoomToSelection: () => void
  undo: () => void
  redo: () => void
}

/** The canvas's keyboard shortcuts, which act unless a field has focus or a deck is being presented. */
export function useCanvasKeys(actions: CanvasKeyActions): void {
  const latest = useRef(actions)
  latest.current = actions

  useEffect(() => {
    let held = false
    const onKeyDown = (e: KeyboardEvent) => {
      if (presenting()) return
      if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'f') {
        e.preventDefault()
        latest.current.find()
        return
      }
      if (typing(e.target)) return
      const act = latest.current
      const mod = e.metaKey || e.ctrlKey
      const erase = e.key === 'Delete' || e.key === 'Backspace'
      const way = WAYS.get(e.key)
      if (e.key === ' ') {
        e.preventDefault()
        if (!held) {
          held = true
          act.hold(true)
        }
      } else if (e.key === 'Escape') {
        act.clear()
      } else if (erase && (act.picking() || act.selecting()) && !slideTextSelected()) {
        e.preventDefault()
        act.remove()
      } else if (mod && e.code === 'KeyG' && act.selecting()) {
        e.preventDefault()
        if (e.altKey) act.frameSelection()
        else if (e.shiftKey) act.ungroup()
        else act.group()
      } else if (
        mod &&
        e.key.toLowerCase() === 'd' &&
        !e.shiftKey &&
        !e.altKey &&
        act.canDuplicate()
      ) {
        e.preventDefault()
        if (!e.repeat) act.duplicate()
      } else if (mod && e.key.toLowerCase() === 'a') {
        e.preventDefault()
        act.selectAll()
      } else if (mod && e.key.toLowerCase() === 'z') {
        e.preventDefault()
        if (e.shiftKey) act.redo()
        else act.undo()
      } else if (e.key === 'Tab' && !mod && !e.altKey && !e.shiftKey && !control(e.target)) {
        if (act.branch('child')) e.preventDefault()
      } else if (e.key === 'Enter' && !e.altKey && !e.shiftKey && !e.repeat && !control(e.target)) {
        if (act.branch('sibling')) e.preventDefault()
      } else if (way && !mod && !e.altKey && !e.shiftKey && (!control(e.target) || keyButton(e.target))) {
        if (act.step(way)) e.preventDefault()
      } else if (PAGE_KEYS.has(e.key) && !mod && !e.altKey && !e.shiftKey) {
        if ((!control(e.target) || keyButton(e.target)) && act.page(e.key as PageKey)) e.preventDefault()
      } else if (e.shiftKey && !mod && !e.altKey && (e.code === 'Digit1' || e.code === 'Digit2')) {
        e.preventDefault()
        if (e.repeat) return
        if (e.code === 'Digit1') act.zoomToFit()
        else act.zoomToSelection()
      }
    }
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key !== ' ') return
      held = false
      latest.current.hold(false)
    }
    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('keyup', onKeyUp)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('keyup', onKeyUp)
    }
  }, [])
}
