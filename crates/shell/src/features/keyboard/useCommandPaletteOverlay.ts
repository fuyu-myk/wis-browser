/**
 * Chrome-side orchestration for the command palette overlay.
 *
 * Cmd+L (or any other handler that dispatches the
 * `wis-command-palette-open` DOM event) toggles a full-window overlay
 * webview that hosts `PaletteSurface`. The palette always closes itself,
 * sinking out before it calls `hideOverlay('palette')`, and broadcasts a
 * Tauri event so this hook resets the toggle state.
 */

import { useCallback, useEffect, useRef } from 'react'
import type { UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import { useOverlay } from '@/hooks/useOverlay'
import { useMenuClaim } from '@/hooks/useMenuGate'
import { COMMAND_PALETTE_OPEN_EVENT } from '@/features/keyboard/useKeyActions'
import { watchLayout } from '@/lib/layoutWatch'
import { emitInWindow, listenInWindow } from '@/lib/windowEvents'

const PALETTE_FOCUS_EVENT = 'wis-overlay-palette-focus'
const PALETTE_CLOSED_EVENT = 'wis-overlay-palette-closed'
const PALETTE_CLOSE_EVENT = 'wis-overlay-palette-close'
const CLOSE_FALLBACK_MS = 600

export function useCommandPaletteOverlay(): void {
  const overlay = useOverlay('palette')
  const openRef = useRef(false)
  const fallbackRef = useRef<number | undefined>(undefined)

  // The palette centers over the content (webview) area.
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
    await emitInWindow(PALETTE_FOCUS_EVENT).catch(() => undefined)
  }, [overlay])

  const close = useCallback(() => {
    void emitInWindow(PALETTE_CLOSE_EVENT).catch(() => undefined)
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
    void commands.ensureOverlay('palette').catch(() => undefined)
  }, [])

  useEffect(() => {
    const handler = () => toggle()
    window.addEventListener(COMMAND_PALETTE_OPEN_EVENT, handler)
    return () => window.removeEventListener(COMMAND_PALETTE_OPEN_EVENT, handler)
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
    void listenInWindow(PALETTE_CLOSED_EVENT, () => {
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
