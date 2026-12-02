/**
 * A page's `alert`, `confirm` or `prompt`, hosted by the `overlay-pagedialog`
 * webview at the top centre of its tab. The answer goes to
 * `page_dialog_respond`; `wis-pagedialog-close` tells the chrome to hide the
 * card and show the next dialog.
 */

import { useEffect, useId, useLayoutEffect, useRef, useState, type FormEvent } from 'react'
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { commands } from '@/bindings/commands'
import { cx } from '@/lib/cx'
import { menusGlass } from '@/lib/glass'
import { useBrowserState } from '@/hooks/useBrowserState'
import { useBrowserStateEvents } from '@/hooks/useBrowserStateEvents'
import { useThemeApply } from '@/hooks/useThemeApply'
import { useEscapeKey, useSurfaceFocus } from '@/hooks/useSurfaceFocus'
import {
  CLOSE_EVENT,
  DISMISS_EVENT,
  HIDE_EVENT,
  READY_EVENT,
  SHOW_EVENT,
  SIZE_EVENT,
  type PageDialogRequest,
  type PageDialogSignal,
} from '@/features/page-prompts/usePageDialogOverlay'

const EXIT_MS = 160
const LEAVE_MESSAGE = 'Leave this page? Changes you made may not be saved.'
const MAX_ANSWER = 65_536

/** What the user set on a card whose tab left the screen. */
interface Draft {
  text: string
  stop: boolean
}

export function PageDialogSurface() {
  const { data: state } = useBrowserState()
  useBrowserStateEvents()
  useThemeApply(state?.settings)
  const glassMenus = menusGlass(state?.settings)

  const [req, setReq] = useState<PageDialogRequest | null>(null)
  const [open, setOpen] = useState(false)
  const [text, setText] = useState('')
  const [stop, setStop] = useState(false)
  const shownRef = useRef<number | null>(null)
  const answeredRef = useRef(false)
  const textRef = useRef('')
  const stopRef = useRef(false)
  const draftsRef = useRef(new Map<number, Draft>())
  const cardRef = useRef<HTMLFormElement | null>(null)
  const labelId = useId()
  const messageId = useId()

  useEffect(() => {
    const own = getCurrentWindow().label
    const drafts = draftsRef.current
    let cancelled = false
    const unlistens: UnlistenFn[] = []
    const keep = (fn: UnlistenFn) => (cancelled ? fn() : unlistens.push(fn))
    const clear = (requestId: number) => {
      if (shownRef.current !== requestId) return
      shownRef.current = null
      setOpen(false)
      setReq(null)
    }

    void listen<PageDialogRequest>(SHOW_EVENT, (e) => {
      if (e.payload.window !== own) return
      const { requestId, defaultText } = e.payload
      shownRef.current = requestId
      answeredRef.current = false
      const draft = drafts.get(requestId)
      textRef.current = draft?.text ?? defaultText ?? ''
      stopRef.current = draft?.stop ?? false
      setReq(e.payload)
      setText(textRef.current)
      setStop(stopRef.current)
      requestAnimationFrame(() => setOpen(true))
    }).then(keep)

    void listen<PageDialogSignal>(HIDE_EVENT, (e) => {
      if (e.payload.window !== own || shownRef.current !== e.payload.requestId) return
      drafts.set(e.payload.requestId, { text: textRef.current, stop: stopRef.current })
      clear(e.payload.requestId)
    }).then(keep)

    void listen<number>(DISMISS_EVENT, (e) => {
      drafts.delete(e.payload)
      if (shownRef.current === e.payload) answeredRef.current = true
      clear(e.payload)
    }).then(keep)

    void emit(READY_EVENT, { window: own })
    return () => {
      cancelled = true
      unlistens.forEach((fn) => fn())
    }
  }, [])

  useLayoutEffect(() => {
    const card = cardRef.current
    if (!req || !card) return
    const report = () => {
      const signal: PageDialogSignal = {
        window: req.window,
        requestId: req.requestId,
        height: card.offsetHeight,
      }
      void emit(SIZE_EVENT, signal)
    }
    report()
    const observer = new ResizeObserver(report)
    observer.observe(card)
    return () => observer.disconnect()
  }, [req])

  useSurfaceFocus(open && req?.requestId)
  useEscapeKey(open, () => respond(false))

  if (!req) return null
  const request = req
  const label = labelFor(request)
  const leaving = request.kind === 'leave'
  const message = leaving ? LEAVE_MESSAGE : request.message

  function respond(accepted: boolean) {
    if (answeredRef.current) return
    answeredRef.current = true
    const answer = accepted && request.kind === 'prompt' ? text : null
    void commands.pageDialogRespond(request.requestId, accepted, answer, stop).catch(() => undefined)
    draftsRef.current.delete(request.requestId)
    const signal: PageDialogSignal = { window: request.window, requestId: request.requestId }
    void emit(CLOSE_EVENT, signal)
    setOpen(false)
    window.setTimeout(() => {
      if (shownRef.current !== request.requestId) return
      shownRef.current = null
      setReq(null)
    }, EXIT_MS)
  }

  function submit(e: FormEvent) {
    e.preventDefault()
    respond(true)
  }

  return (
    <form
      ref={cardRef}
      className={cx('kb-perm-card', 'kb-pagedialog', { 'glass-menus': glassMenus, 'is-open': open })}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby={label ? labelId : message ? messageId : undefined}
      aria-label={label || message ? undefined : 'Message from the page'}
      aria-describedby={label && message ? messageId : undefined}
      onSubmit={submit}
    >
      {label && (
        <span className="kb-pagedialog-host" id={labelId}>
          {label}
        </span>
      )}
      {message && (
        <p className="kb-pagedialog-msg" id={messageId}>
          {message}
        </p>
      )}
      {request.kind === 'prompt' && (
        <input
          className="kb-text-input"
          value={text}
          onChange={(e) => {
            textRef.current = e.currentTarget.value
            setText(e.currentTarget.value)
          }}
          onFocus={(e) => e.currentTarget.select()}
          maxLength={MAX_ANSWER}
          aria-label="Answer"
          spellCheck={false}
          data-autofocus
        />
      )}
      {request.offerStop && (
        <label className="kb-pagedialog-stop">
          <input
            type="checkbox"
            checked={stop}
            onChange={(e) => {
              stopRef.current = e.currentTarget.checked
              setStop(e.currentTarget.checked)
            }}
          />
          <span>Don't let this page show more dialogs</span>
        </label>
      )}
      <div className="kb-perm-actions">
        {request.kind !== 'alert' && (
          <button type="button" className="kb-perm-btn" onClick={() => respond(false)}>
            {leaving ? 'Stay' : 'Cancel'}
          </button>
        )}
        <button type="submit" className="kb-perm-btn is-primary" data-autofocus={request.kind !== 'prompt' || undefined}>
          {leaving ? 'Leave' : 'OK'}
        </button>
      </div>
    </form>
  )
}

function labelFor(request: PageDialogRequest): string | null {
  if (!request.embedded) return request.host
  return request.host ? `${request.host} (embedded)` : 'Embedded page'
}
