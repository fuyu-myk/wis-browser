/** Where a widget panel, its header bar and its resize grip sit. */

const MIN_PANEL_WIDTH = 300
const MAX_PANEL_WIDTH = 680
export const WIDTH_STORAGE_KEY = 'wis-widget-panel-width'
/** Width of the invisible resize strip straddling the panel's inner edge. */
const GRIP_WIDTH = 14
/** Height of the accent header bar docked above the panel (reload button). */
export const HEADER_HEIGHT = 30
/** Duration of the panel's slide-in entrance. */
export const PANEL_ANIM_MS = 220

/** 
 * Slide distance from the dock edge. Capped at 48px to exactly match the
 * backdrop's CSS slide (--wpanel-slide).
 */
export function panelSlideDistance(panelWidth: number): number {
  return Math.min(48, Math.round(panelWidth * 0.15))
}

export interface Rect {
  x: number
  y: number
  width: number
  height: number
}

export function clampWidth(w: number): number {
  const dynamicMax = Math.min(MAX_PANEL_WIDTH, Math.round(window.innerWidth * 0.55))
  return Math.min(dynamicMax, Math.max(MIN_PANEL_WIDTH, Math.round(w)))
}

export function storedWidth(): number {
  try {
    const raw = Number(localStorage.getItem(WIDTH_STORAGE_KEY))
    if (Number.isFinite(raw) && raw > 0) return clampWidth(raw)
  } catch {
    /* ignore */
  }
  return 400
}

/**
 * Floating panel geometry on the rail-nearest side of the content area.
 * Null when the content host isn't mounted.
 */
export function computeGeometry(
  side: 'left' | 'right',
  width: number,
): { panel: Rect; grip: Rect; header: Rect } | null {
  const host = document.querySelector('.kb-content-host')
  if (!host) return null
  const r = host.getBoundingClientRect()
  const top = Math.round(r.top + 8)
  const x = side === 'left' ? Math.round(r.left + 8) : Math.round(r.right - width - 8)
  const y = top + HEADER_HEIGHT
  const height = Math.round(r.height - 16) - HEADER_HEIGHT
  const innerEdge = side === 'left' ? x + width : x
  return {
    header: { x, y: top, width, height: HEADER_HEIGHT },
    panel: { x, y, width, height },
    grip: { x: Math.round(innerEdge - GRIP_WIDTH / 2), y, width: GRIP_WIDTH, height },
  }
}
