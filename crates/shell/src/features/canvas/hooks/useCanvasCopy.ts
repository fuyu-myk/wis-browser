/**
 * Copy, cut, paste and duplicate on the canvas. The keys and the Edit menu
 * arrive as copy, cut and paste events, which WebKit fires on the canvas even
 * with nothing selected as text.
 */

import { useEffect, useRef, useState, type RefObject } from 'react'
import { flushSync } from 'react-dom'

import type { Box, CanvasCard, CanvasDoc } from '@/features/canvas/lib/canvas'
import type { CanvasChannel } from '@/features/canvas/lib/canvasChannel'
import {
  CLIP_TYPE,
  besideOffset,
  clipBounds,
  clipImages,
  clipOf,
  clipText,
  copyInPlace,
  frameContents,
  framesOutside,
  noteFromText,
  pasteOffset,
  placeClip,
  readClip,
  remint,
  withClip,
  withoutClip,
  writeClip,
  type Clip,
} from '@/features/canvas/lib/canvasCopy'
import { pasteSpot } from '@/features/canvas/hooks/useViewportPointer'

import { typing } from '@/features/canvas/components/dom'

type Point = { x: number; y: number }

/** How image cards follow a paste into another workspace. */
export type ClipImages = Pick<CanvasChannel, 'offerImages' | 'takeImages'>

export interface CopyHost {
  doc: () => CanvasDoc
  selection: () => ReadonlySet<string>
  /** The picked frame, if one is. */
  frame: () => string | null
  boxOf: (card: CanvasCard) => Box
  heightOf: (card: CanvasCard) => number
  adopt: (from: readonly CanvasCard[], to: readonly CanvasCard[]) => void
  images: ClipImages
  change: (doc: CanvasDoc) => void
  /** Selects what was just added. */
  show: (clip: Clip) => void
  clear: () => void
}

export interface CanvasCopy {
  /** Copy through the Edit command, for the right-click menu. */
  copy: () => void
  /** Whether anything is selected or picked to duplicate. */
  canDuplicate: () => boolean
  duplicate: () => void
  /** Lays copies over the items for an Alt-drag: what to carry off, or null past a limit. */
  carry: (cards: ReadonlySet<string>, frames: ReadonlySet<string>) => Carried | null
}

export interface Carried {
  doc: CanvasDoc
  cards: ReadonlySet<string>
  frames: ReadonlySet<string>
}

const textSelected = () => !(window.getSelection()?.isCollapsed ?? true)

export function useCanvasCopy(
  viewport: RefObject<HTMLElement>,
  pointer: RefObject<Point | null>,
  canvasPoint: (clientX: number, clientY: number) => Point,
  host: CopyHost,
): CanvasCopy {
  const latest = useRef({ canvasPoint, host })
  latest.current = { canvasPoint, host }

  const [actions] = useState(() => {
    const taking = (): Clip | null => {
      const { host: h } = latest.current
      const doc = h.doc()
      const frame = doc.frames.find((f) => f.id === h.frame())
      if (!frame) return clipOf(doc, h.selection())
      const inside = frameContents(doc, frame, doc.cards.map((c) => ({ ...h.boxOf(c), id: c.id })))
      return clipOf(doc, inside.cards, inside.frames)
    }
    /** Adds the clip moved by (dx, dy) and on clear of the canvas's cards. */
    const add = (clip: Clip, offset: { dx: number; dy: number }): boolean => {
      const { host: h } = latest.current
      const doc = h.doc()
      const start = clipBounds(clip, h.heightOf)
      const area = { ...start, x: start.x + offset.dx, y: start.y + offset.dy }
      const taken: Box[] = [
        ...doc.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: h.heightOf(c) })),
        ...(clip.frames.length > 0 ? framesOutside(doc.frames, area) : []),
      ]
      const placed = remint(placeClip(clip, offset.dx, offset.dy, taken, h.heightOf))
      const next = withClip(doc, placed)
      if (!next) return false
      h.change(next)
      h.show(placed)
      return true
    }
    const paste = (at: Point, clip: Clip | null, text: string) => {
      const note = clip ? null : noteFromText(text, at)
      const source = clip ?? (note ? { cards: [note], edges: [], frames: [] } : null)
      if (source) add(source, pasteOffset(source, at, latest.current.host.heightOf))
    }
    const duplicate = () => {
      const clip = taking()
      if (clip) add(clip, besideOffset(clip, latest.current.host.heightOf))
    }
    const canDuplicate = () => taking() !== null
    const copy = () => void document.execCommand('copy')
    const carry = (cards: ReadonlySet<string>, frames: ReadonlySet<string>): Carried | null => {
      const { host: h } = latest.current
      const doc = h.doc()
      const made = copyInPlace(doc, cards, frames)
      if (!made) return null
      h.adopt(doc.cards.filter((c) => cards.has(c.id)), made.clip.cards)
      flushSync(() => {
        h.change(made.doc)
        h.show(made.clip)
      })
      const ids = (items: ReadonlyArray<{ id: string }>) => new Set(items.map((i) => i.id))
      return { doc: made.doc, cards: ids(made.clip.cards), frames: ids(made.clip.frames) }
    }
    return { taking, paste, duplicate, canDuplicate, copy, carry }
  })

  useEffect(() => {
    let live = true
    const ours = (e: Event) => !typing(e.target) && !textSelected()
    const enable = (e: Event) => {
      if (ours(e) && actions.taking() !== null) e.preventDefault()
    }
    const write = (e: ClipboardEvent, cutting: boolean) => {
      if (!ours(e) || !e.clipboardData) return
      const clip = actions.taking()
      if (!clip) return
      e.preventDefault()
      e.clipboardData.setData(CLIP_TYPE, writeClip(clip))
      const text = clipText(clip)
      if (text !== '') e.clipboardData.setData('text/plain', text)
      const { host: h } = latest.current
      void h.images.offerImages(clipImages(clip)).catch(() => null)
      if (!cutting) return
      h.change(withoutClip(h.doc(), clip))
      h.clear()
    }
    const copy = (e: ClipboardEvent) => write(e, false)
    const cut = (e: ClipboardEvent) => write(e, true)
    const paste = (e: ClipboardEvent) => {
      const data = e.clipboardData
      const el = viewport.current
      if (typing(e.target) || !data || !el || data.files.length > 0) return
      const raw = data.getData(CLIP_TYPE)
      const clip = raw === '' ? null : readClip(raw)
      const text = clip ? '' : data.getData('text/plain')
      if (!clip && text.trim() === '') return
      e.preventDefault()
      const spot = pasteSpot(el, pointer.current)
      const at = latest.current.canvasPoint(spot.x, spot.y)
      const images = clip ? clipImages(clip) : []
      if (images.length === 0) return actions.paste(at, clip, text)
      const show = () => {
        if (live) actions.paste(at, clip, text)
      }
      void latest.current.host.images.takeImages(images).then(show, show)
    }
    window.addEventListener('beforecopy', enable)
    window.addEventListener('beforecut', enable)
    window.addEventListener('copy', copy)
    window.addEventListener('cut', cut)
    window.addEventListener('paste', paste)
    return () => {
      live = false
      window.removeEventListener('beforecopy', enable)
      window.removeEventListener('beforecut', enable)
      window.removeEventListener('copy', copy)
      window.removeEventListener('cut', cut)
      window.removeEventListener('paste', paste)
    }
  }, [viewport, pointer, actions])

  return actions
}
