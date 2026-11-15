import { useEffect, useRef, useState } from 'react'

import { claimMenu, menuClaim, type MenuClaim } from '@/lib/menuGate'

/** Holds the menu gate while `open`, calling `close` when another menu opens. */
export function useExclusiveMenu(open: boolean, close: () => void): void {
  const closeRef = useRef(close)
  closeRef.current = close
  useEffect(() => (open ? claimMenu(() => closeRef.current()) : undefined), [open])
}

/** A claim for a menu tracked in refs. */
export function useMenuClaim(onOther: () => void): MenuClaim {
  const onOtherRef = useRef(onOther)
  onOtherRef.current = onOther
  const [claim] = useState(() => menuClaim(() => onOtherRef.current()))
  useEffect(() => claim.drop, [claim])
  return claim
}
