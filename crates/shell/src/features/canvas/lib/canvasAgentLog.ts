/**
 * A canvas's agent history as it is kept between visits: the log without the
 * agent's reasoning text, and the messages the agent remembers.
 */

import type { WireMessage } from '@/features/ai/lib/ai'

export type LogEntry =
  | { id: number; kind: 'user'; text: string; files: readonly string[]; at?: number }
  | { id: number; kind: 'reply'; text: string }
  | { id: number; kind: 'step'; text: string; details: readonly string[] }
  | { id: number; kind: 'error'; text: string }
  | { id: number; kind: 'think'; text: string; ms: number | null; live: boolean }

export type NewEntry = LogEntry extends infer E ? (E extends LogEntry ? Omit<E, 'id'> : never) : never

export interface KeptLog {
  entries: NewEntry[]
  history: WireMessage[]
}

/** As Rust caps it (`MAX_AGENT_LOG_BYTES` in canvas/store.rs). */
export const MAX_AGENT_LOG_BYTES = 2 * 1024 * 1024
const KEPT_PROMPTS = 100
const MAX_TEXT = 20_000
const MAX_LINE = 1_000
const MAX_DETAILS = 100
const SESSION_GAP_MS = 30 * 60 * 1000

const encoder = new TextEncoder()
const bytes = (value: unknown) => encoder.encode(JSON.stringify(value)).length

/** Never ends on half of a surrogate pair. */
function cut(text: string, most: number): string {
  if (text.length <= most) return text
  const end = /[\uD800-\uDBFF]/.test(text[most - 1]) ? most - 1 : most
  return text.slice(0, end)
}

function keep(entry: LogEntry): NewEntry {
  switch (entry.kind) {
    case 'user': {
      const files = entry.files.slice(0, MAX_DETAILS).map((f) => cut(f, MAX_LINE))
      return { kind: 'user', text: cut(entry.text, MAX_TEXT), files, ...(entry.at === undefined ? {} : { at: entry.at }) }
    }
    case 'think':
      return { kind: 'think', text: '', ms: entry.ms, live: false }
    case 'step':
      return { kind: 'step', text: cut(entry.text, MAX_LINE), details: entry.details.slice(0, MAX_DETAILS).map((d) => cut(d, MAX_LINE)) }
    default:
      return { kind: entry.kind, text: cut(entry.text, MAX_TEXT) }
  }
}

const remembered = (message: WireMessage): WireMessage[] =>
  message.role === 'user' || message.role === 'assistant'
    ? [{ role: message.role, content: cut(message.content, MAX_TEXT) }]
    : []

function fromPrompt(messages: WireMessage[]): WireMessage[] {
  const first = messages.findIndex((m) => m.role === 'user')
  return first < 0 ? [] : messages.slice(first)
}

/** The newest messages, in at most half the limit. */
function memoryOf(history: readonly WireMessage[]): WireMessage[] {
  let memory = history.flatMap(remembered)
  while (memory.length > 0 && bytes(memory) > MAX_AGENT_LOG_BYTES / 2) memory = memory.slice(1)
  return fromPrompt(memory)
}

/** The last 100 prompts and what followed them, as many as fit; null when there is nothing to keep. */
export function writeKeptLog(log: readonly LogEntry[], history: readonly WireMessage[]): string | null {
  const entries = log.filter((e) => e.kind !== 'think' || e.ms !== null).map(keep)
  const prompts = entries.flatMap((e, i) => (e.kind === 'user' ? [i] : []))
  if (prompts.length === 0) return null
  const memory = memoryOf(history)
  let room = MAX_AGENT_LOG_BYTES - bytes({ version: 1, entries: [], history: memory })
  let start = entries.length
  for (const at of prompts.slice(-KEPT_PROMPTS).reverse()) {
    const size = entries.slice(at, start).reduce((sum, e) => sum + bytes(e) + 1, 0)
    if (size > room) break
    room -= size
    start = at
  }
  const newest = prompts[prompts.length - 1]
  const shown = start < entries.length ? entries.slice(start) : entries.slice(newest).filter((e) => e.kind !== 'step')
  return JSON.stringify({ version: 1, entries: shown, history: memory })
}

type Raw = Record<string, unknown>
const isRaw = (value: unknown): value is Raw => typeof value === 'object' && value !== null && !Array.isArray(value)
const strings = (value: unknown): string[] => (Array.isArray(value) ? value.filter((v) => typeof v === 'string') : [])
const time = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value) && value >= 0

function readEntry(raw: unknown): NewEntry[] {
  if (!isRaw(raw) || (raw.kind !== 'think' && typeof raw.text !== 'string')) return []
  const text = typeof raw.text === 'string' ? raw.text : ''
  switch (raw.kind) {
    case 'user':
      return [{ kind: 'user', text, files: strings(raw.files), ...(time(raw.at) ? { at: raw.at } : {}) }]
    case 'reply':
    case 'error':
      return [{ kind: raw.kind, text }]
    case 'step':
      return [{ kind: 'step', text, details: strings(raw.details) }]
    case 'think':
      return [{ kind: 'think', text: '', ms: time(raw.ms) ? raw.ms : null, live: false }]
    default:
      return []
  }
}

function readMessage(raw: unknown): WireMessage[] {
  if (!isRaw(raw) || typeof raw.content !== 'string') return []
  return raw.role === 'user' || raw.role === 'assistant' ? [{ role: raw.role, content: raw.content }] : []
}

/** Null for a history a newer Wis wrote, which is left alone. */
export function readKeptLog(raw: string | null): KeptLog | null {
  const none: KeptLog = { entries: [], history: [] }
  if (!raw) return none
  let data: unknown
  try {
    data = JSON.parse(raw)
  } catch {
    return none
  }
  if (!isRaw(data)) return none
  if (typeof data.version === 'number' && data.version > 1) return null
  if (data.version !== 1) return none
  return {
    entries: Array.isArray(data.entries) ? data.entries.flatMap(readEntry) : [],
    history: fromPrompt(Array.isArray(data.history) ? data.history.flatMap(readMessage) : []),
  }
}

const dayOf = (t: number) => {
  const d = new Date(t)
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()
}

export function whenLabel(at: number, now: number): string {
  const time = new Date(at).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
  const days = Math.round((dayOf(now) - dayOf(at)) / 86_400_000)
  if (days === 0) return `Today, ${time}`
  if (days === 1) return `Yesterday, ${time}`
  const sameYear = new Date(at).getFullYear() === new Date(now).getFullYear()
  const date = new Date(at).toLocaleDateString(undefined, {
    day: 'numeric',
    month: 'short',
    ...(sameYear ? {} : { year: 'numeric' }),
  })
  return `${date}, ${time}`
}

/** 
 * The prompts that open a session (after half an hour without one), headed
 * once the log holds more than one session or one from an earlier day.
 */
export function sessionLabels(log: readonly LogEntry[], now: number): Map<number, string> {
  const starts: Array<[number, number]> = []
  let last: number | undefined
  for (const entry of log) {
    if (entry.kind !== 'user' || entry.at === undefined) continue
    if (last === undefined || entry.at - last > SESSION_GAP_MS) starts.push([entry.id, entry.at])
    last = entry.at
  }
  const headed = starts.length > 1 || (starts.length === 1 && dayOf(starts[0][1]) !== dayOf(now))
  return new Map(headed ? starts.map(([id, at]) => [id, whenLabel(at, now)]) : [])
}
