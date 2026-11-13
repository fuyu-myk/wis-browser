/**
 * Chrome-side orchestration for questions asked with `askConfirm`: shows the
 * full-window `confirm` overlay, sends it the question, and settles the
 * caller's promise with the answer. A new question settles an unanswered one
 * as declined.
 */

import { useEffect, useRef } from 'react'
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { useOverlay } from '@/hooks/useOverlay'
import {
  CONFIRM_ANSWER_EVENT,
  CONFIRM_READY_EVENT,
  CONFIRM_REQUEST_EVENT,
  CONFIRM_SHOW_EVENT,
  type ConfirmAnswer,
  type ConfirmRequest,
  type ShownQuestion,
} from '@/lib/confirm'

interface Pending {
  shown: ShownQuestion
  answer: (confirmed: boolean) => void
}

const fullRect = () => ({ x: 0, y: 0, width: window.innerWidth, height: window.innerHeight })

export function useConfirmOverlay(): void {
  const overlay = useOverlay('confirm')
  const pendingRef = useRef<Pending | null>(null)

  useEffect(() => {
    let cancelled = false
    const unlistens: UnlistenFn[] = []
    const keep = (fn: UnlistenFn) => (cancelled ? fn() : unlistens.push(fn))

    const onRequest = (e: Event) => {
      const { question, answer } = (e as CustomEvent<ConfirmRequest>).detail
      pendingRef.current?.answer(false)
      const shown = { ...question, id: crypto.randomUUID(), window: getCurrentWindow().label }
      pendingRef.current = { shown, answer }
      void overlay
        .show(fullRect())
        .then(() => emit(CONFIRM_SHOW_EVENT, shown))
        .catch(() => {
          if (pendingRef.current?.shown.id !== shown.id) return
          pendingRef.current = null
          answer(false)
        })
    }
    window.addEventListener(CONFIRM_REQUEST_EVENT, onRequest)

    void listen<void>(CONFIRM_READY_EVENT, () => {
      const pending = pendingRef.current
      if (pending) void emit(CONFIRM_SHOW_EVENT, pending.shown).catch(() => undefined)
    }).then(keep)

    void listen<ConfirmAnswer>(CONFIRM_ANSWER_EVENT, ({ payload }) => {
      const pending = pendingRef.current
      if (!pending || pending.shown.id !== payload.id) return
      pendingRef.current = null
      void overlay.hide().catch(() => undefined)
      pending.answer(payload.confirmed)
    }).then(keep)

    const onResize = () => {
      if (pendingRef.current) void overlay.show(fullRect()).catch(() => undefined)
    }
    window.addEventListener('resize', onResize)

    return () => {
      cancelled = true
      window.removeEventListener(CONFIRM_REQUEST_EVENT, onRequest)
      window.removeEventListener('resize', onResize)
      unlistens.forEach((fn) => fn())
      const pending = pendingRef.current
      pendingRef.current = null
      if (pending) {
        void overlay.hide().catch(() => undefined)
        pending.answer(false)
      }
    }
  }, [overlay])
}
