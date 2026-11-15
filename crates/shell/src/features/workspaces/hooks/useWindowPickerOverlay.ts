/**
 * Chrome-side orchestration for the New Window free-workspace picker overlay.
 *
 * The `new_window` keyaction (menu / accelerator, focus-scoped in
 * useKeyActions) dispatches the `wis-window-picker-open` DOM event, which
 * toggles a content-area overlay webview hosting `WindowPickerSurface`. The
 * surface always closes itself, sinking out before it calls
 * `hideOverlay('windowpicker')`, and broadcasts a Tauri event so this hook
 * resets its toggle state.
 */

import { useCallback, useEffect, useRef } from 'react'
import type { UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import { useOverlay } from '@/hooks/useOverlay'
import { useMenuClaim } from '@/hooks/useMenuGate'
import { watchLayout } from '@/lib/layoutWatch'
import { emitInWindow, listenInWindow } from '@/lib/windowEvents'

export const WINDOW_PICKER_OPEN_EVENT = 'wis-window-picker-open'

const PICKER_FOCUS_EVENT = 'wis-overlay-windowpicker-focus'
const PICKER_CLOSED_EVENT = 'wis-overlay-windowpicker-closed'
const PICKER_CLOSE_EVENT = 'wis-overlay-windowpicker-close'
const CLOSE_FALLBACK_MS = 600

export function useWindowPickerOverlay(): void {
  const overlay = useOverlay('windowpicker')
  const openRef = useRef(false)
  const fallbackRef = useRef<number | undefined>(undefined)

  // Center over the content (webview) area.
  const contentRect = () => {
    const host = document.querySelector('.kb-content-host')
    const r = host?.getBoundingClientRect()
    if (!r || r.width === 0) {
      return { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight }
    }
    return {
      x: Math.round(r.x),
      y: Math.round(r.y),
      width: Math.round(r.width),
      height: Math.round(r.height),
    }
  }

  const open = useCallback(async () => {
    await overlay.show(contentRect())
    openRef.current = true
    await emitInWindow(PICKER_FOCUS_EVENT).catch(() => undefined)
  }, [overlay])

  const close = useCallback(() => {
    void emitInWindow(PICKER_CLOSE_EVENT).catch(() => undefined)
    window.clearTimeout(fallbackRef.current)
    fallbackRef.current = window.setTimeout(() => {
      if (!openRef.current) return
      openRef.current = false
      void overlay.hide().catch(() => undefined)
    }, CLOSE_FALLBACK_MS)
  }, [overlay])

  const opening = useRef<Promise<void>>(Promise.resolve())
  const claim = useMenuClaim(() => {
    void opening.current.then(() => {
      if (openRef.current) close()
    })
  })

  const toggle = useCallback(() => {
    if (!openRef.current) {
      claim.hold()
      opening.current = open().catch(() => undefined)
      return
    }
    close()
  }, [open, close, claim])

  useEffect(() => {
    void commands.ensureOverlay('windowpicker').catch(() => undefined)
  }, [])

  useEffect(() => {
    const handler = () => toggle()
    window.addEventListener(WINDOW_PICKER_OPEN_EVENT, handler)
    return () => window.removeEventListener(WINDOW_PICKER_OPEN_EVENT, handler)
  }, [toggle])

  useEffect(() => {
    const onResize = () => {
      if (!openRef.current) return
      void overlay.show(contentRect())
    }
    return watchLayout(document.querySelector('.kb-content-host'), onResize)
  }, [overlay])

  useEffect(() => {
    let unlisten: UnlistenFn | null = null
    let cancelled = false
    void listenInWindow(PICKER_CLOSED_EVENT, () => {
      openRef.current = false
      window.clearTimeout(fallbackRef.current)
      claim.drop()
    }).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })
    return () => {
      cancelled = true
      unlisten?.()
      window.clearTimeout(fallbackRef.current)
    }
  }, [claim])
}
