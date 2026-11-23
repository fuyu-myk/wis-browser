import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MutableRefObject,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react'

import {
  addCard,
  addEdge,
  addFrame,
  canGroup,
  canUngroup,
  expandToGroups,
  frameAround,
  groupCards,
  groupsIn,
  MAX_CARD_HEIGHT,
  MAX_CARD_WIDTH,
  MAX_FRAME_SIZE,
  MIN_CARD_HEIGHT,
  MIN_CARD_WIDTH,
  MIN_FRAME_H,
  MIN_FRAME_W,
  moveFrames,
  newCard,
  newFrame,
  newHtmlCard,
  removeCard,
  removeCards,
  removeEdge,
  removeFrame,
  renameFrame,
  resizeCard,
  resizeFrame,
  hasHeight,
  minHeightOf,
  setCardsCollapsed,
  setCardsFit,
  setFitAll,
  shrinkCards,
  tidyName,
  toCanvas,
  ungroupCards,
  updateCard,
  type Box,
  type CanvasCard,
  type CanvasDoc,
  type CanvasView,
} from '@/features/canvas/lib/canvas'
import { frameContents } from '@/features/canvas/lib/canvasCopy'
import { addCards, fitImages, keepRatio, needsFull, type SizeLimits } from '@/features/canvas/lib/canvasImages'
import { pageCard } from '@/features/canvas/lib/deckPage'
import { cx } from '@/lib/cx'

import { Card, CardEditor, type CardHandlers, type Side } from '@/features/canvas/components/CanvasCard'
import { CanvasEdges, edgeHandlers as edgeHandlersOf, type Linking } from '@/features/canvas/components/CanvasEdges'
import { Frame, type FrameHandlers } from '@/features/canvas/components/CanvasFrame'
import { CanvasGroups, type GroupOutline } from '@/features/canvas/components/CanvasGroups'
import { CanvasMenu } from '@/features/canvas/components/CanvasMenu'
import { canvasMenuItems, menuCard, menuState, type CanvasCommands, type MenuCard } from '@/features/canvas/lib/canvasMenu'
import { CanvasProps } from '@/features/canvas/components/CanvasProps'
import { PageGhost, usePagePull } from '@/features/canvas/components/PagePull'
import { cardKeys } from '@/features/canvas/components/cardKeys'
import { deckHandlers } from '@/features/canvas/components/deckHandlers'
import { follow, thumbSlide, transformOf, typing } from '@/features/canvas/components/dom'
import { dragBase, paintDrag, type DragBase, type Dragged } from '@/features/canvas/components/paintDrag'
import { useAwakeCards } from '@/features/canvas/hooks/useAwakeCards'
import { useCardHealth, type CardPulse } from '@/features/canvas/hooks/useCardHealth'
import { useLiveCard } from '@/features/canvas/hooks/useLiveCard'
import { useCardFit } from '@/features/canvas/hooks/useCardFit'
import { useCanvasKeys } from '@/features/canvas/hooks/useCanvasKeys'
import { useImageInput, type OnImages } from '@/features/canvas/hooks/useImageInput'
import { useCanvasCopy, type ClipImages } from '@/features/canvas/hooks/useCanvasCopy'
import { useCardHeights } from '@/features/canvas/hooks/useCardHeights'
import { useViewportPointer } from '@/features/canvas/hooks/useViewportPointer'
import { slantOf } from '@/features/canvas/lib/canvasShapes'
import { FAR_ZOOM, useSurfaceView, viewTransform } from '@/features/canvas/hooks/useSurfaceView'
import { chosenBoxes, contentBoxes, readable } from '@/features/canvas/lib/canvasZoom'
import { foundBoxes } from '@/features/canvas/lib/canvasFind'
import { toggleTask } from '@/features/canvas/lib/canvasTasks'
import { useCanvasFind } from '@/features/canvas/hooks/useCanvasFind'
import { useSurfaceHandle } from '@/features/canvas/hooks/useSurfaceHandle'
import { useSnapGuides } from '@/features/canvas/hooks/useSnapGuides'
import { useMindMap } from '@/features/canvas/hooks/useMindMap'
import { useBoxSelect } from '@/features/canvas/hooks/useBoxSelect'
import { CanvasFindBar } from '@/features/canvas/components/CanvasFind'

const DRAG_SLOP = 3
const NEW_FRAME_W = 480
const NEW_FRAME_H = 320

interface CanvasSurfaceProps {
  doc: CanvasDoc
  onChange: (doc: CanvasDoc) => void
  onView: (view: CanvasView) => void
  onFit: (grow: (doc: CanvasDoc) => CanvasDoc) => void
  onUndo: () => void
  onRedo: () => void
  onImages: OnImages
  clipImages: ClipImages
  pulse: CardPulse
  handle?: MutableRefObject<SurfaceHandle | null>
}

/** What the canvas agent reads from, and does to, the surface. */
export interface SurfaceHandle {
  selection: () => string[]
  view: () => Box
  heightOf: (card: CanvasCard) => number
  select: (ids: readonly string[]) => void
}

type Selection = ReadonlySet<string>
type Picked = { kind: 'edge' | 'frame'; id: string } | null
type Point = { x: number; y: number }
type Sizing = { kind: 'frame' | 'card' | 'note'; id: string; w: number; h: number }
interface Limits extends SizeLimits {
  /** The size an image card keeps at a width while resizing. */
  keep?: (w: number) => { w: number; h: number }
}
const FRAME_LIMITS: Limits = { minW: MIN_FRAME_W, maxW: MAX_FRAME_SIZE, minH: MIN_FRAME_H, maxH: MAX_FRAME_SIZE }
const CARD_LIMITS: Limits = { minW: MIN_CARD_WIDTH, maxW: MAX_CARD_WIDTH, minH: MIN_CARD_HEIGHT, maxH: MAX_CARD_HEIGHT }

const NONE: Selection = new Set()
const NO_DRAG: DragBase = { bases: new Map(), frames: new Map(), edges: [] }
const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n))
const sameSet = (a: Selection, b: Selection) => a.size === b.size && [...a].every((id) => b.has(id))

export function CanvasSurface({ doc, onChange, onView, onFit, onUndo, onRedo, onImages, clipImages, pulse, handle }: CanvasSurfaceProps) {
  const viewportRef = useRef<HTMLDivElement>(null)
  const layerRef = useRef<HTMLDivElement>(null)
  const zoomRef = useRef<HTMLButtonElement>(null)
  const docRef = useRef(doc)
  docRef.current = doc
  const props = useRef({ onChange, onFit, onUndo, onRedo })
  props.current = { onChange, onFit, onUndo, onRedo }
  const cardEls = useRef(new Map<string, HTMLElement>())
  const frameEls = useRef(new Map<string, HTMLElement>())
  const groupEls = useRef(new Map<string, GroupOutline>())
  const dragged = useRef<Dragged | null>(null)
  const sizing = useRef<Sizing | null>(null)
  const { heights, measuredFor, heightOf, resizes, adopt } = useCardHeights(layerRef, docRef)
  const edgeEls = useRef(new Map<string, SVGGraphicsElement[]>())
  const spaceHeld = useRef(false)
  const [selected, setSelectedState] = useState<Selection>(NONE)
  const selectedRef = useRef(selected)
  const [picked, setPicked] = useState<Picked>(null)
  const pickedRef = useRef(picked)
  pickedRef.current = picked
  const [editing, setEditing] = useState<string | null>(null)
  const [live, setLive] = useLiveCard(viewportRef, cardEls)
  const [renaming, setRenaming] = useState<string | null>(null)
  const [linking, setLinking] = useState<Linking | null>(null)
  const [menu, setMenu] = useState<{ x: number; y: number; at: Point; card?: MenuCard } | null>(null)
  const [panning, setPanning] = useState(false)
  const boxOf = (card: CanvasCard, dx = 0, dy = 0): Box => ({
    x: card.x + dx,
    y: card.y + dy,
    w: card.w,
    h: heights.current.get(card.id) ?? 0,
    slant: slantOf(card),
  })
  const paintRest = () => {
    snapping.paint()
    const s = sizing.current
    const sized = s && (s.kind === 'frame' ? frameEls : cardEls).current.get(s.id)
    if (s && sized) {
      sized.dataset.sizing = ''
      sized.style.width = `${s.w}px`
      if (s.kind !== 'note') sized.style.height = `${s.h}px`
    }
    const d = dragged.current
    if (!d) return
    paintDrag(
      d,
      docRef.current.cards,
      { cards: cardEls.current, frames: frameEls.current, groups: groupEls.current, edges: edgeEls.current },
      boxOf,
    )
  }
  const { view, zoom, schedule, settle: settleView, zoomBy, fitTo, reveal, size } = useSurfaceView(
    viewportRef,
    layerRef,
    zoomRef,
    doc.view,
    onView,
    paintRest,
  )
  const boxing = useBoxSelect({
    doc: () => docRef.current,
    view: () => view.current,
    local: (x, y) => localPoint(x, y),
    heightOf: (id) => cardEls.current.get(id)?.offsetHeight ?? 0,
    selected: () => selectedRef.current,
    select: (ids) => select(ids),
  })
  const marquee = boxing.marquee
  const mind = useMindMap({
    doc: () => docRef.current,
    change: (next) => props.current.onChange(next),
    select: (ids) => select(ids),
    heightOf: (card) => heightOf(card),
    reveal,
  })
  const draft = mind.draft?.card
  const snapping = useSnapGuides({
    doc: () => docRef.current,
    view: () => view.current,
    size,
    boxOf: (card) => boxOf(card),
  })
  const far = zoom < FAR_ZOOM
  const awakeCards = useAwakeCards(viewportRef)
  const wanted = !far && doc.cards.some((c) => c.kind === 'html' && !c.collapsed && awakeCards.awake.has(c.id))
  const health = useCardHealth(pulse, wanted)
  const paused = (card: CanvasCard) =>
    card.kind === 'html' && !(health.running && !far && awakeCards.awake.has(card.id))

  const cardsById = new Map(doc.cards.map((c) => [c.id, c]))
  const boxOfId = (id: string) => {
    const card = cardsById.get(id)
    return card ? boxOf(card) : null
  }
  const frames = useMemo(() => [...doc.frames].sort((a, b) => b.w * b.h - a.w * a.h), [doc.frames])
  const select = (next: Selection) => {
    if (next.size > 0) setPicked(null)
    if (sameSet(next, selectedRef.current)) return
    selectedRef.current = next
    setSelectedState(next)
  }
  const pick = (next: Picked) => {
    if (next) select(NONE)
    setPicked(next)
  }

  const localPoint = (clientX: number, clientY: number) => {
    const rect = viewportRef.current?.getBoundingClientRect()
    return { x: clientX - (rect?.left ?? 0), y: clientY - (rect?.top ?? 0) }
  }
  const drag = (
    e: ReactPointerEvent<HTMLElement>,
    cards: ReadonlySet<string>,
    frameIds: ReadonlySet<string>,
    onClick?: () => void,
    copy = false,
  ) => {
    const start = { px: e.clientX, py: e.clientY }
    let base: DragBase | null = null
    let snap: ReturnType<typeof snapping.move> | null = null
    follow(
      (ev) => {
        const dx = ev.clientX - start.px
        const dy = ev.clientY - start.py
        if (!base && Math.hypot(dx, dy) < DRAG_SLOP) return
        if (!base) {
          const own = { doc: docRef.current, cards, frames: frameIds }
          const made = copy ? copying.carry(cards, frameIds) : own
          base = made ? dragBase(made.doc, made.cards, made.frames) : NO_DRAG
          snap = base === NO_DRAG ? null : snapping.move(base)
        }
        if (!snap) return
        const k = view.current.k
        dragged.current = { ...base, ...snap(dx / k, dy / k, ev.metaKey) }
        schedule()
      },
      () => {
        snapping.clear()
        schedule()
        const d = dragged.current
        dragged.current = null
        if (!d) return onClick?.()
        const move = (doc: CanvasDoc) =>
          moveFrames(doc, new Set(d.frames.keys()), new Set(d.bases.keys()), d.dx, d.dy)
        if (copy) props.current.onFit(move)
        else props.current.onChange(move(docRef.current))
      },
    )
  }

  const resizeFrom = (
    e: ReactPointerEvent<HTMLElement>,
    target: Omit<Sizing, 'kind'>,
    kind: Sizing['kind'],
    limits: Limits,
    commit: (doc: CanvasDoc, w: number, h: number) => CanvasDoc,
  ) => {
    const start = { px: e.clientX, py: e.clientY }
    const item = [...docRef.current.cards, ...docRef.current.frames].find((i) => i.id === target.id)
    const box = { id: target.id, x: item?.x ?? 0, y: item?.y ?? 0, w: target.w, h: target.h }
    const fit = snapping.resize(box, { x: true, y: kind !== 'note' && !limits.keep }, (w, h) =>
      limits.keep
        ? limits.keep(w)
        : { w: clamp(w, limits.minW, limits.maxW), h: kind === 'note' ? target.h : clamp(h, limits.minH, limits.maxH) },
    )
    follow(
      (ev) => {
        const k = view.current.k
        const size = fit(target.w + (ev.clientX - start.px) / k, target.h + (ev.clientY - start.py) / k, ev.metaKey)
        sizing.current = { kind, id: target.id, ...size }
        schedule()
      },
      () => {
        snapping.clear()
        schedule()
        const s = sizing.current
        sizing.current = null
        if (s) delete (s.kind === 'frame' ? frameEls : cardEls).current.get(s.id)?.dataset.sizing
        if (s) props.current.onChange(commit(docRef.current, s.w, s.h))
      },
    )
  }

  const placeFrame = (box: Box) => {
    const made = newFrame(box)
    props.current.onChange(addFrame(docRef.current, made))
    pick({ kind: 'frame', id: made.id })
    setRenaming(made.id)
  }

  const commands = useRef<CanvasCommands>({
    group() {
      const current = docRef.current
      if (canGroup(current, selectedRef.current)) props.current.onChange(groupCards(current, selectedRef.current))
    },
    ungroup() {
      const current = docRef.current
      if (canUngroup(current, selectedRef.current)) props.current.onChange(ungroupCards(current, selectedRef.current))
    },
    frameSelection() {
      const boxes = docRef.current.cards.filter((c) => selectedRef.current.has(c.id)).map((c) => boxOf(c))
      if (boxes.length > 0) placeFrame(frameAround(boxes))
    },
    newFrame(at) {
      placeFrame({ x: at.x, y: at.y, w: NEW_FRAME_W, h: NEW_FRAME_H })
    },
    fitAll() {
      props.current.onChange(setFitAll(docRef.current, !docRef.current.fitAll))
    },
    zoomToFit: () => fitTo(contentBoxes(docRef.current, boxOf)),
    zoomToSelection() {
      const boxes = chosenBoxes(docRef.current, boxOf, selectedRef.current, pickedRef.current)
      fitTo(boxes.length > 0 ? boxes : contentBoxes(docRef.current, boxOf))
    },
    collapse() {
      const open = menuState(docRef.current, selectedRef.current, false).restore
      setEditing(null)
      props.current.onChange(setCardsCollapsed(docRef.current, [...selectedRef.current], !open))
    },
    shrink() {
      props.current.onChange(shrinkCards(docRef.current, [...selectedRef.current]))
    },
    addImage(at) {
      imageInput.pick(at)
    },
    extractPage(id, place = {}) {
      const taken = docRef.current.cards.map((c) => ({ x: c.x, y: c.y, w: c.w, h: heightOf(c) }))
      const made = pageCard(docRef.current, id, place, taken)
      if (!made) return
      props.current.onChange(addCards(docRef.current, [made]))
      select(new Set([made.id]))
    },
    copy: () => copying.copy(),
    duplicate: () => copying.duplicate(),
    newCard(at) {
      select(NONE)
      mind.open(newCard(at.x, at.y))
    },
    newHtmlCard(at) {
      const made = newHtmlCard(at.x, at.y)
      props.current.onChange(addCard(docRef.current, made))
      select(new Set([made.id]))
      setEditing(made.id)
    },
    editCard(id) {
      select(expandToGroups(docRef.current, new Set([id])))
      setLive(null)
      setEditing(id)
    },
    remove() {
      const current = docRef.current
      const target = pickedRef.current
      if (target?.kind === 'edge') props.current.onChange(removeEdge(current, target.id))
      else if (target?.kind === 'frame') props.current.onChange(removeFrame(current, target.id))
      else if (selectedRef.current.size > 0) props.current.onChange(removeCards(current, selectedRef.current))
      select(NONE)
      setPicked(null)
    },
  }).current

  useSurfaceHandle(handle, selectedRef, view, heightOf, (ids) => select(new Set(ids)))

  const refit = useCardFit(doc, cardEls, sizing, onFit)

  const onlySelected = () => (selectedRef.current.size === 1 ? [...selectedRef.current][0] : undefined)
  const keys = cardKeys({ doc: docRef, els: cardEls.current, fit: (grow) => props.current.onFit(grow), move: mind.step })
  useCanvasKeys({
    selecting: () => selectedRef.current.size > 0,
    picking: () => pickedRef.current !== null,
    hold(on) {
      spaceHeld.current = on
      setPanning(on)
    },
    clear() {
      select(NONE)
      setPicked(null)
      setLive(null)
    },
    ...commands,
    canDuplicate: () => copying.canDuplicate(),
    find: () => finding.show(onlySelected()),
    branch(way) {
      const id = onlySelected()
      if (id !== undefined) mind.branch(id, way)
      return id !== undefined
    },
    step(way) {
      const id = onlySelected()
      if (id !== undefined) keys.step(id, way)
      return id !== undefined
    },
    page(key) {
      const id = onlySelected()
      return id !== undefined && keys.page(id, key)
    },
    selectAll: () => select(new Set(docRef.current.cards.map((c) => c.id))),
    undo: () => props.current.onUndo(),
    redo: () => props.current.onRedo(),
  })

  const liveCard = live === null ? undefined : cardsById.get(live)
  const liveGone = live !== null && (!liveCard || paused(liveCard) || liveCard.collapsed !== undefined)
  useEffect(() => {
    if (liveGone) setLive(null)
  }, [liveGone, setLive])

  const pan = (e: ReactPointerEvent<HTMLDivElement>) => {
    const start = { px: e.clientX, py: e.clientY, x: view.current.x, y: view.current.y }
    follow(
      (ev) => {
        view.current = { ...view.current, x: start.x + ev.clientX - start.px, y: start.y + ev.clientY - start.py }
        schedule()
      },
      settleView,
    )
  }

  const onBackgroundDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button === 1 || (e.button === 0 && spaceHeld.current)) {
      e.preventDefault()
      pan(e)
      return
    }
    if (e.button !== 0 || (e.target as Element).closest('.canvas-card')) return
    setPicked(null)
    boxing.start(e)
  }

  const canvasPoint = (clientX: number, clientY: number) => {
    const p = localPoint(clientX, clientY)
    return toCanvas(view.current, p.x, p.y)
  }
  const pull = usePagePull(viewportRef, docRef, canvasPoint, commands.extractPage)

  const onBackgroundDoubleClick = (e: ReactMouseEvent<HTMLDivElement>) => {
    if ((e.target as Element).closest('.canvas-card, .canvas-frame')) return
    commands.newCard(canvasPoint(e.clientX, e.clientY))
  }

  const onContextMenu = (e: ReactMouseEvent<HTMLDivElement>) => {
    if (typing(e.target)) return
    e.preventDefault()
    const target = e.target as Element
    const card = target.closest<HTMLElement>('[data-card]')?.dataset.card
    const frameId = target.closest<HTMLElement>('[data-frame]')?.dataset.frame
    const edge = target.closest<SVGElement>('[data-edge]')?.dataset.edge
    if (card && !selectedRef.current.has(card))
      select(e.metaKey ? new Set([card]) : expandToGroups(docRef.current, new Set([card])))
    else if (frameId) pick({ kind: 'frame', id: frameId })
    else if (edge) pick({ kind: 'edge', id: edge })
    const opened = docRef.current.cards.find((c) => c.id === card)
    setMenu({ x: e.clientX, y: e.clientY, at: canvasPoint(e.clientX, e.clientY), card: opened && menuCard(opened) })
  }
  const closeMenu = useCallback(() => setMenu(null), [])
  const pointer = useViewportPointer(viewportRef)
  const imageInput = useImageInput(viewportRef, pointer, canvasPoint, onImages)
  const finding = useCanvasFind(doc, {
    els: { cards: cardEls.current, frames: frameEls.current, edges: edgeEls.current },
    go: (found) => fitTo(foundBoxes(docRef.current, boxOf, found)),
    sheet: (id, at) => handlers.sheet(id, at),
    flip: (id, at) => handlers.flip(id, at),
    show(id) {
      const card = docRef.current.cards.find((c) => c.id === id)
      const { w, h } = size()
      if (card && !readable(boxOf(card), view.current, w, h)) fitTo([boxOf(card)])
    },
    done: () => viewportRef.current?.focus({ preventScroll: true }),
  })
  const copying = useCanvasCopy(viewportRef, pointer, canvasPoint, {
    doc: () => docRef.current,
    selection: () => selectedRef.current,
    frame: () => (pickedRef.current?.kind === 'frame' ? pickedRef.current.id : null),
    boxOf,
    heightOf,
    adopt,
    images: clipImages,
    change: (next) => props.current.onChange(next),
    show(clip) {
      const outer = [...clip.frames].sort((a, b) => b.w * b.h - a.w * a.h)[0]
      if (outer) pick({ kind: 'frame', id: outer.id })
      else select(new Set(clip.cards.map((c) => c.id)))
    },
    clear() {
      select(NONE)
      setPicked(null)
    },
  })

  const handlers = useRef<CardHandlers>({
    register(id, el) {
      const old = cardEls.current.get(id)
      if (old && old !== el) resizes.current?.unobserve(old)
      if (el) {
        cardEls.current.set(id, el)
        resizes.current?.observe(el)
        if (el.classList.contains('is-html')) awakeCards.watch(el)
      } else {
        if (old) awakeCards.unwatch(old)
        cardEls.current.delete(id)
        heights.current.delete(id)
        measuredFor.current.delete(id)
      }
    },
    link(card: CanvasCard, side: Side, e) {
      if (e.button !== 0) return
      e.stopPropagation()
      const box = boxOf(card)
      const [sx, sy, ox, oy] = {
        top: [box.x + box.w / 2, box.y, 0, -1],
        right: [box.x + box.w, box.y + box.h / 2, 1, 0],
        bottom: [box.x + box.w / 2, box.y + box.h, 0, 1],
        left: [box.x, box.y + box.h / 2, -1, 0],
      }[side]
      setLinking({ sx, sy, ox, oy, x: sx, y: sy })
      let latest = { x: e.clientX, y: e.clientY }
      let pending = 0
      const update = () => {
        pending = 0
        const at = canvasPoint(latest.x, latest.y)
        setLinking({ sx, sy, ox, oy, x: at.x, y: at.y })
      }
      follow(
        (ev) => {
          latest = { x: ev.clientX, y: ev.clientY }
          if (pending === 0) pending = requestAnimationFrame(update)
        },
        (ev) => {
          cancelAnimationFrame(pending)
          setLinking(null)
          const target = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>('[data-card]')
          const to = target?.dataset.card
          if (to && to !== card.id) props.current.onChange(addEdge(docRef.current, card.id, to))
        },
      )
    },
    down(card, e) {
      if (e.button !== 0 || spaceHeld.current) return
      e.stopPropagation()
      const own = e.metaKey ? new Set([card.id]) : expandToGroups(docRef.current, new Set([card.id]))
      const current = selectedRef.current
      const wasSelected = current.has(card.id)
      if (e.shiftKey) {
        const next = new Set(current)
        for (const id of own) {
          if (wasSelected) next.delete(id)
          else next.add(id)
        }
        select(next)
        return
      }
      const moving = wasSelected && !e.metaKey ? current : own
      if (moving !== current) select(moving)
      const settle = () => {
        if (moving === current && !sameSet(current, own)) select(own)
      }
      const slide = card.deck && thumbSlide(e.target)
      if (slide !== undefined) pull.start(card.id, slide, e, settle)
      else drag(e, moving, NONE, settle, e.altKey)
    },
    edit(id) {
      commands.editCard(id)
    },
    use(id) {
      select(expandToGroups(docRef.current, new Set([id])))
      setEditing(null)
      setLive(id)
    },
    resize(target, e) {
      if (e.button !== 0) return
      e.stopPropagation()
      setLive(null)
      select(new Set([target.id]))
      const box = { id: target.id, w: target.w, h: heightOf(target) }
      const kind = hasHeight(target) ? 'card' : 'note'
      const keep = target.image && ((w: number) => keepRatio(target, 'w', w))
      const limits = { ...CARD_LIMITS, minH: minHeightOf(target), keep }
      resizeFrom(e, box, kind, limits, (doc, w, h) => resizeCard(doc, target.id, w, h))
    },
    restore(id) {
      props.current.onChange(setCardsCollapsed(docRef.current, [id], false))
    },
    fit(id) {
      const card = docRef.current.cards.find((c) => c.id === id)
      if (card?.image || card?.deck || card?.table) props.current.onChange(fitImages(docRef.current, [id]))
      else if (card?.fit) refit(id)
      else props.current.onChange(setCardsFit(docRef.current, [id], true))
    },
    commit(id, text) {
      setEditing(null)
      const current = docRef.current.cards.find((c) => c.id === id)
      if (!current) return
      if (text.trim() === '') props.current.onChange(removeCard(docRef.current, id))
      else if (text !== current.text) props.current.onChange(updateCard(docRef.current, id, { text }))
    },
    next(id, text, way) {
      setEditing(null)
      mind.finish(id, text, way)
    },
    check(id, line) {
      const current = docRef.current.cards.find((c) => c.id === id)
      const text = current && toggleTask(current.text, line)
      if (current && text !== current.text) props.current.onChange(updateCard(docRef.current, id, { text }))
    },
    ...deckHandlers({
      doc: docRef,
      change: (next) => props.current.onChange(next),
      fit: (grow) => props.current.onFit(grow),
      stopEditing: () => setEditing(null),
    }),
  }).current

  const edgeHandlers = useRef(edgeHandlersOf(edgeEls.current, (id) => pick({ kind: 'edge', id }))).current

  const frameHandlers = useRef<FrameHandlers>({
    register(id, el) {
      if (el) frameEls.current.set(id, el)
      else frameEls.current.delete(id)
    },
    down(target, e) {
      if (e.button !== 0 || spaceHeld.current) return
      e.stopPropagation()
      pick({ kind: 'frame', id: target.id })
      const current = docRef.current
      const inside = frameContents(current, target, current.cards.map((c) => ({ ...boxOf(c), id: c.id })))
      drag(e, inside.cards, inside.frames, undefined, e.altKey)
    },
    resize(target, e) {
      if (e.button !== 0) return
      e.stopPropagation()
      pick({ kind: 'frame', id: target.id })
      resizeFrom(e, target, 'frame', FRAME_LIMITS, (doc, w, h) => resizeFrame(doc, target.id, w, h))
    },
    rename(id) {
      pick({ kind: 'frame', id })
      setRenaming(id)
    },
    renamed(id, title) {
      setRenaming(null)
      const before = docRef.current.frames.find((f) => f.id === id)
      const tidy = title === null ? '' : tidyName(title)
      if (before && tidy !== '' && tidy !== before.title) props.current.onChange(renameFrame(docRef.current, id, tidy))
    },
  }).current

  const registerGroup = (group: string, outline: GroupOutline | null) => {
    if (outline) groupEls.current.set(group, outline)
    else groupEls.current.delete(group)
  }

  return (
    <>
      <div
        className={cx('canvas-viewport', { 'is-panning': panning })}
        ref={viewportRef}
        tabIndex={-1}
        onPointerDown={onBackgroundDown}
        onDoubleClick={onBackgroundDoubleClick}
        onContextMenu={onContextMenu}
        onDragOver={imageInput.onDragOver}
        onDrop={imageInput.onDrop}
      >
        <div className="canvas-layer" ref={layerRef} style={{ transform: viewTransform(view.current) }}>
          {frames.map((f) => (
            <Frame
              key={f.id}
              frame={f}
              selected={picked?.kind === 'frame' && picked.id === f.id}
              renaming={renaming === f.id}
              handlers={frameHandlers}
            />
          ))}
          <CanvasEdges
            edges={doc.edges}
            boxOf={boxOfId}
            selected={picked?.kind === 'edge' ? picked.id : null}
            linking={linking}
            onPick={edgeHandlers.pick}
            register={edgeHandlers.register}
          />
          {selected.size > 0 && (
            <CanvasGroups groups={groupsIn(doc, selected)} boxOf={boxOfId} register={registerGroup} />
          )}
          {doc.cards.map((card) => (
            <Card
              key={card.id}
              card={card}
              selected={selected.has(card.id)}
              alone={card.deck !== undefined && selected.size === 1}
              editing={editing === card.id}
              live={live === card.id}
              paused={paused(card)}
              sharp={needsFull(card, zoom, window.devicePixelRatio)}
              found={finding.scope?.id === card.id ? (finding.inCard ?? undefined) : undefined}
              handlers={handlers}
            />
          ))}
          {draft && (
            <div
              key={draft.id}
              className="canvas-card is-selected is-editing"
              style={{ width: draft.w, transform: transformOf(draft.x, draft.y) }}
            >
              <CardEditor text="" onDone={(text) => mind.commit(text)} onNext={(text, way) => mind.commit(text, way)} />
            </div>
          )}
          {pull.ghost && <PageGhost card={pull.ghost} ghostRef={pull.ghostRef} />}
          <svg className="canvas-guides" ref={snapping.layer} aria-hidden />
        </div>
        {marquee && (
          <div
            className="canvas-marquee"
            style={{ left: marquee.x, top: marquee.y, width: marquee.w, height: marquee.h }}
          />
        )}
        {doc.cards.length === 0 && doc.frames.length === 0 && !draft && (
          <p className="canvas-hint">Double-click anywhere to add a card</p>
        )}
        <button
          ref={zoomRef}
          type="button"
          className="canvas-zoom"
          title="Back to 100%"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => zoomBy(1 / view.current.k)}
        />
      </div>
      <CanvasFindBar find={finding} />
      <CanvasProps
        doc={doc}
        selected={selected}
        picked={picked}
        heightOf={heightOf}
        onChange={(next) => props.current.onChange(next)}
      />
      {health.safe && (
        <p className="canvas-notice canvas-safe" role="status">
          HTML cards are paused: this canvas stopped responding last time.
          <button type="button" onClick={health.runAnyway}>
            Run cards
          </button>
        </p>
      )}
      {menu && (
        <CanvasMenu
          x={menu.x}
          y={menu.y}
          items={canvasMenuItems(
            menu.at,
            menuState(doc, selected, picked !== null, picked?.kind === 'frame'),
            commands,
            menu.card,
          )}
          onClose={closeMenu}
        />
      )}
    </>
  )
}
