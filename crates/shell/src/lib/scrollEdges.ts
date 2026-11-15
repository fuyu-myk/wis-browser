/** Which ends of a scroller have content cut off past them. */
export interface ScrollEdges {
  start: boolean
  end: boolean
}

export type ScrollAxis = 'x' | 'y'

/** Browsers round scroll offsets. */
const SLACK = 1

export function scrollEdges(offset: number, scrollSize: number, clientSize: number): ScrollEdges {
  return {
    start: offset > SLACK,
    end: offset + clientSize < scrollSize - SLACK,
  }
}

/** How far in, in px, content fades out at a cut-off edge. */
export const EDGE_FADE = 24

export function edgeFade(
  offset: number,
  scrollSize: number,
  clientSize: number,
): { start: number; end: number } {
  const clamp = (past: number) => Math.min(EDGE_FADE, Math.max(0, past))
  return { start: clamp(offset), end: clamp(scrollSize - clientSize - offset) }
}

type Scroller = Pick<
  HTMLElement,
  | 'scrollTop'
  | 'scrollHeight'
  | 'clientHeight'
  | 'scrollLeft'
  | 'scrollWidth'
  | 'clientWidth'
  | 'toggleAttribute'
> & { style: Pick<CSSStyleDeclaration, 'getPropertyValue' | 'setProperty'> }

function setFade(el: Scroller, name: string, px: number): void {
  const value = `${px}px`
  if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value)
}

/**
 * Sets `data-cut-start` and `data-cut-end` on `el` while content is cut off
 * there, and `--cut-start` and `--cut-end` to each end's fade.
 */
export function markScrollEdges(el: Scroller, axis: ScrollAxis): void {
  const box =
    axis === 'y'
      ? ([el.scrollTop, el.scrollHeight, el.clientHeight] as const)
      : ([el.scrollLeft, el.scrollWidth, el.clientWidth] as const)
  const edges = scrollEdges(...box)
  el.toggleAttribute('data-cut-start', edges.start)
  el.toggleAttribute('data-cut-end', edges.end)
  const fade = edgeFade(...box)
  setFade(el, '--cut-start', fade.start)
  setFade(el, '--cut-end', fade.end)
}

/** Keeps the marks current through scrolls, resizes and settling transitions. */
export function watchScrollEdges(el: HTMLElement, axis: ScrollAxis): () => void {
  const mark = () => markScrollEdges(el, axis)
  const observer = new ResizeObserver(mark)
  observer.observe(el)
  el.addEventListener('scroll', mark, { passive: true })
  el.addEventListener('transitionend', mark)
  mark()
  return () => {
    observer.disconnect()
    el.removeEventListener('scroll', mark)
    el.removeEventListener('transitionend', mark)
  }
}
