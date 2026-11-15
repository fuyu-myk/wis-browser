const MENU_CLAIM_EVENT = 'wis-menu-claim'

/**
 * Closes whichever menu holds the gate, then calls `onOther` once when a
 * later menu claims it. Returns the release, for a menu that closes itself.
 */
export function claimMenu(onOther: () => void, gate: EventTarget = window): () => void {
  const token = {}
  gate.dispatchEvent(new CustomEvent(MENU_CLAIM_EVENT, { detail: token }))
  const listener = (e: Event) => {
    if ((e as CustomEvent).detail === token) return
    gate.removeEventListener(MENU_CLAIM_EVENT, listener)
    onOther()
  }
  gate.addEventListener(MENU_CLAIM_EVENT, listener)
  return () => gate.removeEventListener(MENU_CLAIM_EVENT, listener)
}

export interface MenuClaim {
  hold: () => void
  drop: () => void
}

export function menuClaim(onOther: () => void, gate: EventTarget = window): MenuClaim {
  let release: (() => void) | null = null
  const drop = () => {
    release?.()
    release = null
  }
  return {
    hold: () => {
      drop()
      release = claimMenu(onOther, gate)
    },
    drop,
  }
}
