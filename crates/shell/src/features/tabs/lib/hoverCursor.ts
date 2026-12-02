/**
 * Whether the cursor, read from the window (`cursorInWindow`), is still on a
 * tab row. With no reading (off macOS) the row keeps it.
 */
export function cursorOnRow(
  row: { left: number; top: number; right: number; bottom: number },
  at: [number, number] | null,
): boolean {
  if (!at) return true
  const [x, y] = at
  return x >= row.left && x <= row.right && y >= row.top && y <= row.bottom
}
