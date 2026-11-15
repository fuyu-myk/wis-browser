type Box = Pick<HTMLElement, 'getBoundingClientRect'>

/** Scrolls `list` just enough to show `row`, and nothing else. */
export function revealInList(list: Box & { scrollTop: number }, row: Box): void {
  const view = list.getBoundingClientRect()
  const item = row.getBoundingClientRect()
  if (item.top < view.top) list.scrollTop -= Math.ceil(view.top - item.top)
  else if (item.bottom > view.bottom) list.scrollTop += Math.ceil(item.bottom - view.bottom)
}
