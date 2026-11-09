/**
 * "Send to canvas" in the page menu: what a right-click sends (the selection,
 * else the image, else the link, else the page) and the rows that send it, the
 * canvas opened last first, then a few others and a new one.
 */

import type { CanvasTarget, SentItem } from '@/bindings/types'
import { isWebUrl } from '@/lib/url'

/** How many other canvases the menu lists. */
export const MAX_OTHER_CANVASES = 4
const OTHERS = 'Send to another canvas'
const WHAT = { quote: 'selection', image: 'image', link: 'link', page: 'page' } as const

export type Sending = Exclude<SentItem, { kind: 'image' }> | { kind: 'image'; src: string; name: string }

export interface SendRow {
  id: string
  label: string
  /** A heading drawn above the row. */
  section?: string
  /** What a screen reader says for a row whose label leans on its heading. */
  spoken?: string
  canvas: string | null
  fresh: boolean
}

interface Clicked {
  selection: string | null
  imageSrc: string | null
  linkHref: string | null
  linkText: string | null
}

/** An image's file name from its address, or empty. */
function fileOf(src: string): string {
  const file = new URL(src).pathname.split('/').filter(Boolean).pop() ?? ''
  try {
    return decodeURIComponent(file)
  } catch {
    return file
  }
}

export function sentItemFor(clicked: Clicked, page: { url: string; title: string } | null): Sending | null {
  const onWeb = page !== null && isWebUrl(page.url)
  if (onWeb && clicked.selection?.trim()) {
    return { kind: 'quote', text: clicked.selection, url: page.url, title: page.title }
  }
  if (clicked.imageSrc && isWebUrl(clicked.imageSrc)) {
    return { kind: 'image', src: clicked.imageSrc, name: fileOf(clicked.imageSrc) }
  }
  if (clicked.linkHref && isWebUrl(clicked.linkHref)) {
    return { kind: 'link', url: clicked.linkHref, text: clicked.linkText ?? '' }
  }
  return onWeb ? { kind: 'page', url: page.url, title: page.title } : null
}

/** `canvases` is null when the list could not be had in time. */
export function sendRows(item: Sending, canvases: readonly CanvasTarget[] | null): SendRow[] {
  const what = WHAT[item.kind]
  if (canvases === null) return [{ id: 'send-canvas', label: `Send ${what} to canvas`, canvas: null, fresh: false }]
  const [last, ...others] = canvases
  if (!last) return [{ id: 'send-new', label: `Send ${what} to a new canvas`, canvas: null, fresh: true }]
  const listed = others.slice(0, MAX_OTHER_CANVASES)
  return [
    { id: 'send-last', label: `Send ${what} to “${last.name}”`, canvas: last.id, fresh: false },
    ...listed.map((canvas, i) => ({
      id: `send-${canvas.id}`,
      label: canvas.name,
      spoken: `Send ${what} to “${canvas.name}”`,
      canvas: canvas.id,
      fresh: false,
      ...(i === 0 ? { section: OTHERS } : {}),
    })),
    {
      id: 'send-new',
      label: 'New canvas',
      spoken: `Send ${what} to a new canvas`,
      canvas: null,
      fresh: true,
      ...(listed.length === 0 ? { section: OTHERS } : {}),
    },
  ]
}

export const sentToast = (name: string): string => `Sent to “${name}”`
