/** Where the workspace picker's menus sit. */

/** A popover's left edge and width. */
export interface Span {
  left: number
  width: number
}

/**
 * A popover under an anchor at `anchorLeft`, `margin` inside a sidebar from
 * `left` to `right`: `wanted` wide when that fits, or as wide as the sidebar
 * allows (`'fill'`).
 */
export function sidebarSpan(
  anchorLeft: number,
  { left, right }: { left: number; right: number },
  wanted: number | 'fill',
  margin: number,
): Span {
  const room = Math.max(0, right - left - 2 * margin)
  const width = wanted === 'fill' ? room : Math.min(wanted, room)
  return { left: Math.max(left + margin, Math.min(anchorLeft, right - margin - width)), width }
}
