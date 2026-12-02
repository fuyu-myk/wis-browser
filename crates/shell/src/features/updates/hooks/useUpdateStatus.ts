import { useCallback, useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import { commands } from '@/bindings/commands'
import type { AppUpdateStatus } from '@/bindings/types'
import { errorMessage } from '@/lib/errors'
import { showToast } from '@/lib/toast'

const UPDATE_EVENT = 'wis-update-status'

interface UpdateControls {
  status: AppUpdateStatus
  restarting: boolean
  restart: () => void
  later: () => void
  checkNow: () => void
}

/** The app's update state (`system/updates.rs`), shared by every window. */
export function useUpdateStatus(): UpdateControls {
  const [status, setStatus] = useState<AppUpdateStatus>({ state: 'idle' })
  const [restarting, setRestarting] = useState(false)

  useEffect(() => {
    let cancelled = false
    let heard = false
    let unlisten: UnlistenFn | null = null
    void listen<AppUpdateStatus>(UPDATE_EVENT, (e) => {
      if (cancelled) return
      heard = true
      setStatus(e.payload)
    })
      .then((fn) => {
        if (cancelled) fn()
        else unlisten = fn
        return cancelled ? null : commands.updateStatus()
      })
      .then((current) => {
        if (current && !cancelled && !heard) setStatus(current)
      })
      .catch((err: unknown) => {
        // eslint-disable-next-line no-console
        console.warn('update status', err)
      })
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])

  const restart = useCallback(() => {
    setRestarting(true)
    commands.updateRestart().catch((err: unknown) => {
      setRestarting(false)
      showToast(errorMessage(err))
    })
  }, [])
  const later = useCallback(() => {
    commands.updateDismiss().catch((err: unknown) => showToast(errorMessage(err)))
  }, [])
  const checkNow = useCallback(() => {
    commands.updateCheckNow().catch((err: unknown) => showToast(errorMessage(err)))
  }, [])

  return { status, restarting, restart, later, checkNow }
}
