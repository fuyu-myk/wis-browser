/**
 * The canvas page's requests to Rust over `wisCanvas`: each message carries an
 * id, and Rust's reply, evaluated into the page, settles the matching request.
 */

import type { AiFetchResponse, AiSearchResult, StreamEvent } from '@/bindings/types'
import type { WireMessage } from '@/features/ai/lib/ai'
import type { CanvasSummary } from '@/features/canvas/lib/canvas'
import type { DocumentKind, DocumentOutcome } from '@/features/canvas/lib/canvasAttach'
import type { DeckKind } from '@/features/canvas/lib/canvasDeck'
import type { TableKind } from '@/features/canvas/lib/cardTable'
import { readMicEvent, type MicEvent } from '@/features/canvas/lib/canvasDictation'
import { readSent, type SentItem } from '@/features/canvas/lib/canvasSent'

export interface LoadedCanvas {
  id: string
  name: string
  doc: string
  updatedAt: number
}

export interface CanvasAiStatus {
  available: boolean
  model: string
  /** Whether this platform can dictate prompts, and read PDF and Word files. */
  dictation?: boolean
  documents?: boolean
}

export interface CanvasModels {
  models: { id: string; name: string }[]
  /** The canvas's own choice; `null` follows the assistant's model. */
  selected: string | null
  assistant: string
}

export interface CanvasAiChat {
  request_id: string
  messages: WireMessage[]
  skip_reasoning?: boolean
  no_tools?: boolean
}

export interface CanvasChannel {
  reply: (raw: unknown) => void
  /** Rust pushes a streaming AI event for the request it names. */
  ai: (requestId: unknown, event: unknown) => void
  list: () => Promise<CanvasSummary[]>
  /** The canvas opened last in this workspace. */
  opened: () => Promise<string | null>
  load: (canvas: string) => Promise<LoadedCanvas>
  create: (name?: string) => Promise<CanvasSummary>
  rename: (canvas: string, name: string) => Promise<CanvasSummary>
  save: (canvas: string, doc: string) => Promise<null>
  remove: (canvas: string) => Promise<null>
  /** Reports running HTML cards; resolves true when they should start paused. */
  pulse: (canvas: string, state: 'start' | 'beat' | 'stop') => Promise<boolean>
  aiStatus: () => Promise<CanvasAiStatus>
  /** Streams events to `onEvent` until the request settles. */
  aiChat: (chat: CanvasAiChat, onEvent: (event: StreamEvent) => void) => Promise<null>
  aiCancel: (requestId: string) => Promise<null>
  /** How far this tab reaches below its pane (see `features/canvas/lib/canvasGround.ts`). */
  ground: () => Promise<unknown>
  aiModels: () => Promise<CanvasModels>
  aiSetModel: (model: string | null) => Promise<null>
  aiWebSearch: (query: string) => Promise<AiSearchResult[]>
  aiWebFetch: (url: string) => Promise<AiFetchResponse>
  /** Text from a PDF or word processor file, given as base64. */
  aiReadDocument: (kind: DocumentKind, data: string, maxChars: number) => Promise<DocumentOutcome>
  /** The canvas's agent history as last kept, or null. */
  loadAgentLog: (canvas: string) => Promise<string | null>
  /** Keeps the canvas's agent history, or drops it for null. */
  saveAgentLog: (canvas: string, log: string | null) => Promise<null>
  /** Stores an image, and its preview when given, both as base64; resolves to its id. */
  putImage: (data: string, preview?: string) => Promise<string>
  /** Opens a PDF, PowerPoint or Word file, given as base64, as slides whose pictures Rust keeps. */
  openDeck: (kind: DeckKind, data: string) => Promise<unknown>
  /** Reads a spreadsheet, given as base64, as a table; `partial` when only the file's start was sent. */
  openTable: (kind: TableKind, partial: boolean, data: string) => Promise<unknown>
  /** The images a copy holds, which a paste in another workspace may take. */
  offerImages: (ids: string[]) => Promise<null>
  /** Brings offered images into this workspace, for a paste to show. */
  takeImages: (ids: string[]) => Promise<null>
  /** Starts on-device dictation; what it hears arrives through `onMic`. */
  aiMicStart: () => Promise<null>
  aiMicStop: () => Promise<null>
  /** Rust pushes what dictation hears. */
  mic: (event: unknown) => void
  onMic: (listener: (event: MicEvent) => void) => () => void
  /** Rust hands over an item sent to a canvas from a page. */
  /** Whether a listener placed or held the item; Rust keeps it otherwise. */
  sent: (raw: unknown) => boolean
  /** A listener answers whether it placed or held the item. */
  onSent: (listener: (canvas: string, item: SentItem) => boolean) => () => void
  /** Keeps an item for a canvas this tab does not show. */
  keep: (canvas: string, item: SentItem) => Promise<null>
  /** The canvas the latest load asked for, until it fails. */
  loading: () => string | null
  onLoadFailed: (listener: (canvas: string) => void) => () => void
}

interface Waiting {
  resolve: (value: unknown) => void
  reject: (error: Error) => void
}

const UNAVAILABLE = 'Canvases are not available here.'
const IMAGE_ID = /^[0-9a-f]{32}$/

/** The canvas a tab opens: the one it names, else the one opened last, else
 *  the most recently changed. */
export function openingCanvas(
  canvases: readonly CanvasSummary[],
  wanted: string | null,
  opened: string | null,
): CanvasSummary | undefined {
  return canvases.find((c) => c.id === wanted) ?? canvases.find((c) => c.id === opened) ?? canvases[0]
}

/** On Linux, where the engine cannot tell frames apart, each message opens
 *  with the tab's token, which only the canvas page holds. */
export function sealMessage(token: string | null, text: string): string {
  return token === null ? text : `${token}\n${text}`
}

export function createCanvasChannel(post: ((text: string) => void) | null): CanvasChannel {
  let next = 1
  const waiting = new Map<number, Waiting>()
  const streams = new Map<string, (event: StreamEvent) => void>()
  const hearing = new Set<(event: MicEvent) => void>()
  const receiving = new Set<(canvas: string, item: SentItem) => boolean>()
  let loading: string | null = null
  const failing = new Set<(canvas: string) => void>()

  function request<T>(message: Record<string, unknown>): Promise<T> {
    if (post === null) return Promise.reject(new Error(UNAVAILABLE))
    const id = next
    next += 1
    return new Promise<T>((resolve, reject) => {
      waiting.set(id, { resolve: (value) => resolve(value as T), reject })
      post(JSON.stringify({ id, ...message }))
    })
  }

  function reply(raw: unknown) {
    if (typeof raw !== 'object' || raw === null) return
    const { id, ok, value, error } = raw as Record<string, unknown>
    if (typeof id !== 'number') return
    const pending = waiting.get(id)
    if (pending === undefined) return
    waiting.delete(id)
    if (ok === true) pending.resolve(value ?? null)
    else pending.reject(new Error(typeof error === 'string' ? error : 'The canvas request failed.'))
  }

  function ai(requestId: unknown, event: unknown) {
    if (typeof requestId !== 'string' || typeof event !== 'object' || event === null) return
    if (typeof (event as { type?: unknown }).type !== 'string') return
    streams.get(requestId)?.(event as StreamEvent)
  }

  return {
    reply,
    ai,
    list: () => request({ op: 'list' }),
    opened: () =>
      request<unknown>({ op: 'opened' }).then((value) => (typeof value === 'string' ? value : null)),
    load: (canvas) => {
      loading = canvas
      return request<LoadedCanvas>({ op: 'load', canvas }).catch((error: unknown) => {
        if (loading === canvas) {
          loading = null
          for (const listener of failing) listener(canvas)
        }
        throw error
      })
    },
    create: (name) => request({ op: 'create', name }),
    rename: (canvas, name) => request({ op: 'rename', canvas, name }),
    save: (canvas, doc) => request({ op: 'save', canvas, doc }),
    remove: (canvas) => request({ op: 'delete', canvas }),
    pulse: (canvas, state) =>
      request<unknown>({ op: 'pulse', canvas, state }).then(
        (value) => typeof value === 'object' && value !== null && (value as { safe?: unknown }).safe === true,
      ),
    aiStatus: () => request({ op: 'aiStatus' }),
    aiChat: (chat, onEvent) => {
      streams.set(chat.request_id, onEvent)
      return request<null>({ op: 'aiChat', ...chat }).finally(() => streams.delete(chat.request_id))
    },
    aiCancel: (requestId) => request({ op: 'aiCancel', request_id: requestId }),
    ground: () => request({ op: 'ground' }),
    aiModels: () => request({ op: 'aiModels' }),
    aiSetModel: (model) => request({ op: 'aiSetModel', model }),
    aiWebSearch: (query) => request({ op: 'aiWebSearch', query }),
    aiWebFetch: (url) => request({ op: 'aiWebFetch', url }),
    aiReadDocument: (kind, data, maxChars) => request({ op: 'aiReadDocument', kind, max_chars: maxChars, data }),
    putImage: (data, preview) =>
      request<unknown>({ op: 'putImage', data, preview }).then((value) => {
        const id = typeof value === 'object' && value !== null ? (value as { id?: unknown }).id : undefined
        if (typeof id !== 'string' || !IMAGE_ID.test(id)) throw new Error('Wis could not keep that image.')
        return id
      }),
    openDeck: (kind, data) => request<unknown>({ op: 'openDeck', kind, data }),
    openTable: (kind, partial, data) => request<unknown>({ op: 'openTable', kind, partial, data }),
    loadAgentLog: (canvas) =>
      request<unknown>({ op: 'loadAgentLog', canvas }).then((value) => (typeof value === 'string' ? value : null)),
    saveAgentLog: (canvas, log) => request({ op: 'saveAgentLog', canvas, log }),
    offerImages: (ids) => request({ op: 'offerImages', ids }),
    takeImages: (ids) => request({ op: 'takeImages', ids }),
    aiMicStart: () => request({ op: 'aiMicStart' }),
    aiMicStop: () => request({ op: 'aiMicStop' }),
    mic: (raw) => {
      const event = readMicEvent(raw)
      if (event) for (const listener of hearing) listener(event)
    },
    onMic: (listener) => {
      hearing.add(listener)
      return () => hearing.delete(listener)
    },
    sent: (raw) => {
      if (typeof raw !== 'object' || raw === null) return false
      const { canvas, item } = raw as Record<string, unknown>
      const read = readSent(item)
      if (typeof canvas !== 'string' || read === null) return false
      let taken = false
      for (const listener of receiving) taken = listener(canvas, read) || taken
      return taken
    },
    onSent: (listener) => {
      receiving.add(listener)
      return () => receiving.delete(listener)
    },
    keep: (canvas, item) => request({ op: 'keep', canvas, item }),
    loading: () => loading,
    onLoadFailed: (listener) => {
      failing.add(listener)
      return () => failing.delete(listener)
    },
  }
}
