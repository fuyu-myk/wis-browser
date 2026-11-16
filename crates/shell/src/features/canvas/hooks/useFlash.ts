import { useCallback, useRef } from 'react'

const NOTICE_MS = 4000

type SetNotice = (update: (shown: string | null) => string | null) => void

export function useFlash(setNotice: SetNotice): (message: string) => void {
  const timer = useRef(0)
  return useCallback(
    (message: string) => {
      window.clearTimeout(timer.current)
      setNotice(() => message)
      timer.current = window.setTimeout(() => setNotice((shown) => (shown === message ? null : shown)), NOTICE_MS)
    },
    [setNotice],
  )
}
