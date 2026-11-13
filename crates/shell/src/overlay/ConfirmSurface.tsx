/**
 * A question asked with `askConfirm`, hosted by the full-window
 * `overlay-confirm` webview so it shows above the page. Answering hides the
 * overlay and tells the chrome; Cancel takes focus first.
 */

import { useEffect, useState } from 'react'
import { emit, listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'

import { commands } from '@/bindings/commands'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { useBrowserState } from '@/hooks/useBrowserState'
import { useBrowserStateEvents } from '@/hooks/useBrowserStateEvents'
import { useSurfaceFocus } from '@/hooks/useSurfaceFocus'
import { useThemeApply } from '@/hooks/useThemeApply'
import { cx } from '@/lib/cx'
import { menusGlass } from '@/lib/glass'
import {
  CONFIRM_ANSWER_EVENT,
  CONFIRM_READY_EVENT,
  CONFIRM_SHOW_EVENT,
  type ConfirmAnswer,
  type ShownQuestion,
} from '@/lib/confirm'

export function ConfirmSurface() {
  const { data: state } = useBrowserState()
  useBrowserStateEvents()
  useThemeApply(state?.settings)
  const glassMenus = menusGlass(state?.settings)
  const [shown, setShown] = useState<ShownQuestion | null>(null)
  useSurfaceFocus(shown)

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | null = null
    const window = getCurrentWindow().label
    void listen<ShownQuestion>(CONFIRM_SHOW_EVENT, ({ payload }) => {
      if (payload.window === window) setShown(payload)
    }).then((fn) => {
      if (cancelled) {
        fn()
        return
      }
      unlisten = fn
      void emit(CONFIRM_READY_EVENT).catch(() => undefined)
    })
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])

  const answer = (confirmed: boolean) => {
    if (!shown) return
    setShown(null)
    void commands.hideOverlay('confirm').catch(() => undefined)
    const reply: ConfirmAnswer = { id: shown.id, confirmed }
    void emit(CONFIRM_ANSWER_EVENT, reply).catch(() => undefined)
  }

  return (
    <div className={cx({ 'glass-menus': glassMenus })}>
      <ConfirmDialog
        open={shown !== null}
        title={shown?.title ?? ''}
        message={shown?.message}
        confirmLabel={shown?.confirmLabel ?? ''}
        onConfirm={() => answer(true)}
        onCancel={() => answer(false)}
      />
    </div>
  )
}
