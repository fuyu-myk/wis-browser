export const transformOf = (x: number, y: number): string => `translate3d(${x}px,${y}px,0)`

/** Whether keys go to a field rather than the canvas. */
export const typing = (target: EventTarget | null): boolean =>
  target instanceof Element && target.closest('input, textarea') !== null

export const presenting = (): boolean => document.querySelector('.canvas-show') !== null

/** A deck's slide button or a table's button, which leave the arrow keys to the canvas. */
export const keyButton = (target: EventTarget | null): boolean =>
  target instanceof Element && target.closest('.canvas-deck-thumb, .canvas-table button') !== null

/** The slide whose button `target` is in, if any. */
export function thumbSlide(target: EventTarget | null): number | undefined {
  const slide = target instanceof Element ? target.closest<HTMLElement>('.canvas-deck-thumb')?.dataset.slide : undefined
  return slide === undefined ? undefined : Number(slide)
}

/** Whether text is selected on a deck's slide, which Delete and Backspace leave alone. */
export function slideTextSelected(): boolean {
  const selection = window.getSelection()
  const node = selection && !selection.isCollapsed ? selection.anchorNode : null
  const el = node instanceof Element ? node : node?.parentElement
  return el?.closest('.canvas-deck-text') != null
}

/** Whether Enter, Tab and the arrow keys belong to a focused control. */
export const control = (target: EventTarget | null): boolean =>
  target instanceof Element &&
  target.closest('button, a[href], select, summary, [role="button"], [role="menuitem"], [contenteditable="true"]') !== null

export function readBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ''))
    reader.onerror = () => reject(reader.error ?? new Error('The file could not be read.'))
    reader.readAsDataURL(file)
  })
}

export function follow(move: (e: PointerEvent) => void, done: (e: PointerEvent) => void): void {
  const up = (e: PointerEvent) => {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('pointercancel', up)
    done(e)
  }
  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', up)
  window.addEventListener('pointercancel', up)
}
