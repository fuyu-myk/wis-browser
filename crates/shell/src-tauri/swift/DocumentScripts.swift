// The scripts the renderer (`Slides.swift`) runs in a page Quick Look made of
// a Word file, in their own content world, reaching the page through
// prototypes since its elements' names could shadow `document`'s own.

enum DocumentScripts {
    /// Lays a Word document Quick Look made out in pages, one column each.
    /// With the `layout` Rust read (JSON), it puts back what Quick Look
    /// drops: page breaks before paragraphs, table alignment, sections that
    /// run on, and each section's header and footer in every page's margins,
    /// where Quick Look writes them into the text. Then how many pages there
    /// are, and each of the first `max` pages' size and lines of text as
    /// fractions; null when the page makes no sense.
    static let pages = PageScripts.lineSpans + """
const query = (sel) => Document.prototype.querySelector.call(document, sel)
const made = (tag) => Document.prototype.createElement.call(document, tag)
const closest = (node, sel) => (node ? Element.prototype.closest.call(node, sel) : null)
const add = (parent, kid) => Node.prototype.appendChild.call(parent, kid)
const body = query('body')
const sections = Array.from(body?.children ?? []).filter((el) => el.tagName === 'DIV')
if (sections.length === 0) return null
const px = (v) => parseFloat(v) || 0
const first = getComputedStyle(sections[0])
const margin = { left: px(first.paddingLeft), right: px(first.paddingRight), top: px(first.paddingTop), bottom: px(first.paddingBottom) }
const width = px(first.width)
const pageW = width + margin.left + margin.right
const known = [[595, 842], [612, 792], [842, 595], [792, 612]].find(([w]) => Math.abs(w - pageW) < 4)
const pageH = height > 0 && Math.abs(pageWidth - pageW) < 4 ? height : known ? known[1] : pageW < 700 ? pageW * Math.SQRT2 : pageW / Math.SQRT2
const side = (n) => n >= 144 && n <= 14400
const plan = typeof layout === 'string' ? JSON.parse(layout) : null
const own = plan?.sections?.[0]
const top = own?.top > 0 ? own.top : margin.top
const bottom = own?.bottom > 0 ? own.bottom : margin.bottom
if (top + bottom <= pageH - 72) Object.assign(margin, { top, bottom })
if (width < 72 || !side(pageW) || !side(pageH) || margin.top + margin.bottom > pageH - 72) return null
const columnH = pageH - margin.top - margin.bottom
const flow = made('div')
flow.style.cssText = `position:absolute; left:${margin.left}px; top:${margin.top}px; width:${width}px; height:${columnH}px; column-width:${width}px; column-gap:${margin.left + margin.right}px; column-fill:auto;`
sections.forEach((section, i) => {
  for (const [name, value] of [['padding', '0'], ['min-height', '0'], ['width', 'auto'], ['overflow', 'visible'], ['position', 'static']]) {
    section.style.setProperty(name, value, 'important')
  }
  if (i > 0) section.style.breakBefore = 'column'
  add(flow, section)
})
body.style.margin = '0'
add(body, flow)
const sheet = made('style')
sheet.textContent = `img { max-width: 100%; max-height: ${columnH}px; object-fit: contain; }`
add(query('head') ?? body, sheet)

// Quick Look's blocks lined up with the file's.
const squash = (text) => text.replace(/[\\s\\u0085\\u200b-\\u200d\\ufeff\\f]/g, '')
const runsOn = new Set()
const headers = new Map()
const footers = new Map()
const display = new Map()
const placed = []
const marked = []
const part = (at) => (Number.isInteger(at) ? plan.parts[at] : null)
if (plan && Array.isArray(plan.blocks) && Array.isArray(plan.sections) && Array.isArray(plan.parts)) {
  const dom = sections.flatMap((section) => Array.from(section.children).filter((el) => el.tagName !== 'STYLE'))
  const flat = dom.map((el) => squash(el.textContent))
  const bySection = plan.sections.map(() => [])
  for (const block of plan.blocks) bySection[block.section]?.push(block)
  const wanted = []
  const last = plan.sections.length - 1
  plan.sections.forEach((section, s) => {
    for (const key of part(section.header)?.keys ?? []) wanted.push({ role: 'header', s, key })
    for (const block of bySection[s]) wanted.push({ role: 'body', s, block, key: block.text })
    if (plan.cut && s === last) return
    for (const key of part(section.footer)?.keys ?? []) wanted.push({ role: 'footer', s, key })
  })
  const fits = (item, k) => {
    const tag = dom[k].tagName
    const text = flat[k]
    if (item.role === 'header' && tag !== 'DIV') return false
    if (item.role === 'body' && Boolean(item.block.table) !== (tag === 'TABLE')) return false
    if (item.key === '') return text === ''
    return item.role === 'footer' ? text.startsWith(item.key) : text.includes(item.key)
  }
  const bodyWanted = wanted.filter((item) => item.role === 'body').length
  const missable = Math.floor(0.1 * bodyWanted)
  const found = new Array(wanted.length).fill(null)
  const began = performance.now()
  let at = 0
  let misses = 0
  let lined = true
  for (let i = 0; i < wanted.length && lined; i++) {
    const item = wanted[i]
    if (item.role === 'body') {
      for (let k = at; k < Math.min(dom.length, at + 4) && !found[i]; k++) {
        if (fits(item, k)) {
          found[i] = dom[k]
          at = k + 1
        }
      }
      if (!found[i]) misses++
    } else if ((i === 0 || found[i - 1]) && at < dom.length && fits(item, at)) {
      found[i] = dom[at]
      at++
    }
    lined = misses <= missable && performance.now() - began < 1500
  }
  const bodyFound = wanted.filter((item, i) => item.role === 'body' && found[i]).length
  const furnitureFound = wanted.every((item, i) => item.role === 'body' || found[i])
  if (lined && bodyWanted > 0 && bodyFound >= 0.9 * bodyWanted) {
    wanted.forEach((item, i) => {
      const el = found[i]
      if (!el) return
      if (item.role !== 'body') {
        if (!furnitureFound) return
        const kept = item.role === 'header' ? headers : footers
        kept.set(item.s, [...(kept.get(item.s) ?? []), el])
        return
      }
      const block = item.block
      placed.push([el, item.s])
      if (block.before) el.style.breakBefore = 'column'
      if (block.align) {
        el.style.marginLeft = 'auto'
        el.style.marginRight = block.align === 'center' ? 'auto' : '0'
      }
      if (block.runs_on) runsOn.add(el)
      if (block.marks?.length || block.rows?.length) marked.push([el, block])
    })
    for (const kept of [headers, footers]) {
      for (const [s, els] of kept) {
        const letters = els.reduce((n, el) => n + el.textContent.length, 0)
        const parts = els.reduce((n, el) => n + Element.prototype.querySelectorAll.call(el, '*').length, 0)
        if (letters > 4000 || parts > 512) {
          kept.delete(s)
          continue
        }
        for (const el of els) {
          display.set(el, el.style.display)
          el.style.display = 'none'
        }
      }
    }
  }
}

const texts = (root) => Document.prototype.createTreeWalker.call(document, root, NodeFilter.SHOW_TEXT)
const filled = (r, block) => r.toString().trim() !== '' ||
  Array.from(Element.prototype.querySelectorAll.call(block, 'img, svg, table, canvas, object, embed, video')).some((el) => r.intersectsNode(el))
// Word's own page starts.
const decoded = () => Promise.all(Array.from(Document.prototype.querySelectorAll.call(document, 'img')).map((img) => img.decode().catch(() => {})))
if (marked.length > 0) await decoded()
const wordStarts = new Map()
const wordEnds = new Map()
const unseenLetters = /[\\s\\u0085\\u200b-\\u200d\\ufeff\\f]/g
const unseenLetter = /[\\s\\u0085\\u200b-\\u200d\\ufeff\\f]/
const after = (el, piece) => Node.prototype.insertBefore.call(el.parentNode, piece, el.nextSibling)
const unnamed = (rest) => {
  for (let clone = rest; clone?.nodeType === Node.ELEMENT_NODE; clone = clone.firstChild) Element.prototype.removeAttribute.call(clone, 'id')
}
const lettersOf = (el) => {
  const nodes = []
  const starts = []
  let text = ''
  for (let walk = texts(el), n = walk.nextNode(); n; n = walk.nextNode()) {
    const kept = n.data.replace(unseenLetters, '')
    if (kept === '') continue
    nodes.push(n)
    starts.push(text.length)
    text += kept
  }
  const spot = (k) => {
    let lo = 0
    let hi = starts.length - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (starts[mid] <= k) lo = mid
      else hi = mid - 1
    }
    let left = k - (starts[lo] ?? 0)
    const data = nodes[lo]?.data ?? ''
    for (let j = 0; j < data.length; j++) {
      if (unseenLetter.test(data[j])) continue
      if (left-- === 0) return [nodes[lo], j]
    }
    return null
  }
  return { text, spot }
}
const found = []
const locate = (el, block) => {
  if (el.tagName === 'TABLE') {
    const all = Array.from(Element.prototype.querySelectorAll.call(el, ':scope > thead > tr, :scope > tbody > tr, :scope > tr'))
    if (!Array.isArray(block.rows) || all.length !== block.row_count) return
    const blocked = []
    for (let i = 0, reach = 0; i < all.length; i++) {
      blocked.push(reach > i)
      for (const cell of all[i].cells) reach = Math.max(reach, i + (cell.rowSpan === 0 ? all.length - i : cell.rowSpan || 1))
    }
    for (const [row, page] of block.rows.slice(0, 64)) {
      if (row === 0) found.push({ el, kind: 'before', page })
      else if (Number.isInteger(row) && row > 0 && row < all.length && !blocked[row]) found.push({ el, kind: 'row', row: all[row], page })
    }
    return
  }
  if (!Array.isArray(block.marks)) return
  const { text, spot } = lettersOf(el)
  const drift = Math.max(0, text.length - (Number(block.letters) || text.length))
  for (const mark of block.marks.slice(0, 16)) {
    const page = mark?.page
    if (mark?.at === 0 && !mark.lead) {
      found.push({ el, kind: 'before', page })
      continue
    }
    const next = String(mark?.after ?? '')
    const expected = (Number(mark?.at) || 0) + drift
    if (mark?.picture) {
      const point = range()
      const before = expected > 0 ? spot(Math.min(expected, text.length) - 1) : null
      if (before) point.setStart(before[0], before[1] + 1)
      else point.setStart(el, 0)
      const pictures = Array.from(Element.prototype.querySelectorAll.call(el, 'img, svg, object'))
      const counted = pictures[Number(mark.pictures) || 0]
      const picture = counted && point.comparePoint(counted, 0) >= 0 ? counted : pictures.find((p) => point.comparePoint(p, 0) >= 0)
      if (picture) {
        const at = range()
        at.setStartBefore(picture)
        found.push({ el, kind: 'split', picture, point: at, page })
        continue
      }
    }
    if (next === '') {
      found.push({ el, kind: 'after', page })
      continue
    }
    let best = -1
    for (let k = text.indexOf(next); k >= 0; k = text.indexOf(next, k + 1)) {
      if (best < 0 || Math.abs(k - expected) < Math.abs(best - expected)) best = k
      if (k > expected) break
    }
    const near = best >= 0 && Math.abs(best - expected) <= Math.max(32, text.length / 10)
    const at = near ? spot(best) : null
    if (!at) continue
    const point = range()
    point.setStart(at[0], at[1])
    found.push({ el, kind: 'split', point, page })
  }
}
for (const [el, block] of marked) {
  const before = found.length
  try {
    locate(el, block)
  } catch {
    found.length = before
  }
}
const columnOf = (x) => Math.floor((x + window.scrollX) / pageW)
const placeOf = (rect) => (rect ? columnOf(rect.left) * columnH + rect.top + window.scrollY - margin.top : undefined)
const pointOf = (f) => {
  const r = range()
  if (f.kind === 'split') r.setStart(f.point.startContainer, f.point.startOffset)
  else if (f.kind === 'after') r.setStartAfter(f.el)
  else r.setStartBefore(f.kind === 'row' ? f.row : f.el)
  return r
}
for (const f of found) {
  if (f.kind === 'split' && f.picture) f.place = placeOf(f.picture.getClientRects()[0])
  else if (f.kind === 'split') {
    const r = range()
    r.setStart(f.point.startContainer, f.point.startOffset)
    r.setEnd(f.point.startContainer, f.point.startOffset + 1)
    f.place = placeOf(r.getClientRects()[0])
  } else if (f.kind === 'after') {
    const rects = f.el.getClientRects()
    const last = rects[rects.length - 1]
    f.place = last ? columnOf(last.left) * columnH + last.bottom + window.scrollY - margin.top : undefined
  } else f.place = placeOf((f.kind === 'row' ? f.row : f.el).getClientRects()[0])
}
const sane = (() => {
  const ordered = found.filter((f) => Number.isInteger(f.page) && f.place !== undefined).sort((a, b) => a.page - b.page)
  let pairs = 0
  let good = 0
  let before = { page: 0, place: 0, point: (() => { const r = range(); r.setStart(flow, 0); return r })() }
  for (const f of ordered) {
    const point = pointOf(f)
    if (f.page === before.page + 1) {
      const between = range()
      between.setStart(before.point.startContainer, before.point.startOffset)
      between.setEnd(point.startContainer, point.startOffset)
      if (!between.toString().includes('\\f')) {
        const share = (f.place - before.place) / columnH
        pairs++
        if (share >= 0.5 && share <= 1.6) good++
      }
    }
    before = { page: f.page, place: f.place, point }
  }
  return pairs < 3 || good >= 0.7 * pairs
})()
const byElement = new Map()
for (const f of sane ? found : []) byElement.set(f.el, [...(byElement.get(f.el) ?? []), f])
const apply = (el, marks) => {
  if (el.tagName === 'TABLE') {
    const all = Array.from(Element.prototype.querySelectorAll.call(el, ':scope > thead > tr, :scope > tbody > tr, :scope > tr'))
    const cols = Element.prototype.querySelector.call(el, ':scope > colgroup')
    let end = all.length
    for (const f of marks.filter((f) => f.kind === 'row').sort((a, b) => all.indexOf(b.row) - all.indexOf(a.row))) {
      const r = all.indexOf(f.row)
      const rest = Node.prototype.cloneNode.call(el, false)
      unnamed(rest)
      if (cols) add(rest, Node.prototype.cloneNode.call(cols, true))
      const group = f.row.parentNode === el ? rest : add(rest, Node.prototype.cloneNode.call(f.row.parentNode, false))
      for (const row of all.slice(r, end)) add(group, row)
      end = r
      after(el, rest)
      rest.style.breakBefore = 'column'
      wordStarts.set(rest, f.page)
    }
  } else {
    const justify = getComputedStyle(el).textAlign === 'justify'
    let tail = el
    const splits = marks
      .filter((f) => f.kind === 'split')
      .sort((a, b) => b.point.compareBoundaryPoints(Range.START_TO_START, a.point))
      .filter((f, i, all) => i === 0 || all[i - 1].point.compareBoundaryPoints(Range.START_TO_START, f.point) !== 0)
    for (const f of splits) {
      const cut = range()
      cut.setStart(f.point.startContainer, f.point.startOffset)
      cut.setEnd(el, el.childNodes.length)
      const rest = Node.prototype.cloneNode.call(el, false)
      add(rest, cut.extractContents())
      unnamed(rest)
      after(el, rest)
      if (tail === el) tail = rest
      Object.assign(rest.style, { breakBefore: 'column', textIndent: '0', marginTop: '0' })
      el.style.marginBottom = '0'
      if (justify) el.style.textAlignLast = 'justify'
      if (runsOn.has(el)) runsOn.add(rest)
      wordStarts.set(rest, f.page)
    }
    const ending = marks.find((f) => f.kind === 'after')
    if (ending) {
      tail.style.breakAfter = 'column'
      wordEnds.set(tail, ending.page)
    }
  }
  const opening = marks.find((f) => f.kind === 'before')
  if (opening) {
    el.style.breakBefore = 'column'
    wordStarts.set(el, opening.page)
  }
}
for (const [el, marks] of byElement) {
  try {
    apply(el, marks)
  } catch {}
}
found.length = 0
for (let walk = texts(flow), n = walk.nextNode(); n; n = walk.nextNode()) {
  const at = n.data.indexOf('\\f')
  if (at < 0) continue
  const block = closest(n.parentElement, 'p, li, td, div')
  let lead = false
  if (block) {
    const before = range()
    before.setStart(block, 0)
    before.setEnd(n, at)
    lead = filled(before, block)
  }
  n.data = n.data.replaceAll('\\f', '')
  if (block && !runsOn.has(block)) block.style.setProperty(lead ? 'break-after' : 'break-before', 'column')
}
await decoded()
const sx = window.scrollX, sy = window.scrollY
const zooms = () => {
  const probe = made('div')
  probe.style.cssText = 'position:absolute; left:0; top:0; width:100px; height:1px; zoom:0.5;'
  add(body, probe)
  const scaled = probe.getBoundingClientRect().width < 75
  Element.prototype.remove.call(probe)
  return scaled
}
if (wordStarts.size + wordEnds.size > 0) {
  const flowing = sections.flatMap((section) => Array.from(section.children).filter((el) => el.tagName !== 'STYLE' && el.style.display !== 'none'))
  const leading = new Set(sections.slice(1).map((section) => Array.from(section.children).find((el) => el.tagName !== 'STYLE' && el.style.display !== 'none')))
  const starts = flowing.map((el, i) => i === 0 || el.style.breakBefore === 'column' || flowing[i - 1].style.breakAfter === 'column' || leading.has(el))
  const inner = (els) => els.some((el) => Element.prototype.querySelector.call(el, '[style*="break-"]'))
  const pages = []
  for (let i = 0, from = 0; i <= flowing.length; i++) {
    if (i < flowing.length && (i === 0 || !starts[i])) continue
    const next = flowing[i]
    const els = flowing.slice(from, i)
    const begun = from === 0 ? 0 : wordStarts.get(flowing[from]) ?? wordEnds.get(flowing[from - 1])
    const ends = next ? wordStarts.get(next) ?? wordEnds.get(flowing[i - 1]) : undefined
    if (ends !== undefined && ends === begun + 1 && !inner(els)) pages.push({ els, fits: 0.75, spills: 1 })
    from = i
  }
  const spans = (page) => {
    const first = page.els[0].getClientRects()[0]
    const rects = page.els[page.els.length - 1].getClientRects()
    const last = rects[rects.length - 1]
    return first && last ? columnOf(last.left) - columnOf(first.left) + 1 : 1
  }
  const zoom = (page, z) => {
    for (const el of page.els) el.style.zoom = z === 1 ? '' : String(z)
  }
  for (const page of pages) page.natural = spans(page)
  let trying = pages.filter((page) => page.natural > 1)
  if (trying.length > 0 && !zooms()) trying = []
  for (const page of trying) {
    page.fits = page.natural > 2 ? 0.85 : 0.75
    zoom(page, page.fits)
  }
  const least = trying.map(spans)
  for (const [i, page] of trying.entries()) {
    page.most = least[i]
    if (page.most >= page.natural) zoom(page, 1)
  }
  trying = trying.filter((page) => page.most < page.natural)
  for (let round = 0; round < 4 && trying.length > 0; round++) {
    const tries = trying.map((page) => [page, (page.fits + page.spills) / 2])
    for (const [page, z] of tries) zoom(page, z)
    const taken = tries.map(([page]) => spans(page))
    for (const [i, [page, z]] of tries.entries()) {
      if (taken[i] <= page.most) page.fits = z
      else page.spills = z
    }
  }
  for (const page of trying) zoom(page, page.fits)
}
const end = made('div')
add(flow, end)
const mark = end.getBoundingClientRect()
const ended = mark.left !== 0 || mark.top !== 0 || mark.width !== 0
const count = Math.max(1, ended ? Math.floor((mark.left + sx) / pageW) + 1 : Math.round((flow.scrollWidth + margin.left + margin.right) / pageW))
query('html').style.minWidth = `${count * pageW + 40}px`
const kept = Math.min(count, max)

// Each kept page's header and footer.
const pageOf = (el) => Math.floor((el.getBoundingClientRect().left + sx) / pageW)
const sectionOf = new Array(kept)
const alone = placed.length === 0 && plan?.sections?.length === 1
const startOf = new Map(placed.length > 0 || alone ? [[0, 0]] : [])
for (const [el, s] of placed) {
  const page = pageOf(el)
  if (page < 0 || page >= kept) continue
  if (!startOf.has(s)) startOf.set(s, page)
  if (sectionOf[page] === undefined) sectionOf[page] = s
}
const sectionAt = []
const numbers = []
for (let page = 0, s = startOf.size > 0 ? 0 : undefined; page < kept; page++) {
  s = sectionOf[page] ?? s
  sectionAt.push(s)
  const start = s === undefined ? undefined : plan.sections[s].start
  numbers.push(startOf.get(s) === page && Number.isInteger(start) ? start : page === 0 ? 1 : numbers[page - 1] + 1)
}
const roman = (n) => {
  let out = ''
  for (const [v, r] of [[1000, 'm'], [900, 'cm'], [500, 'd'], [400, 'cd'], [100, 'c'], [90, 'xc'], [50, 'l'], [40, 'xl'], [10, 'x'], [9, 'ix'], [5, 'v'], [4, 'iv'], [1, 'i']]) {
    for (; n >= v; n -= v) out += r
  }
  return out
}
const numeral = (n, format) => {
  if (n < 1 || n > 3999 || !format) return String(n)
  const shown = format.endsWith('Roman') ? roman(n) : String.fromCharCode(97 + ((n - 1) % 26)).repeat(Math.floor((n - 1) / 26) + 1)
  return format.startsWith('upper') ? shown.toUpperCase() : shown
}
const value = (field, page, s) => (field === 'page' ? numeral(numbers[page], plan.sections[s].format) : String(count))
const heads = []
const feet = []
const number = (box, fields, page, s) => {
  const nodes = []
  for (let walk = texts(box), n = walk.nextNode(); n; n = walk.nextNode()) nodes.push(n)
  let from = 0
  for (const field of fields ?? []) {
    const shown = String(field.shown).trim()
    const k = nodes.findIndex((n, i) => i >= from && n.data.trim() === shown)
    if (k < 0) continue
    nodes[k].data = nodes[k].data.replace(shown, value(field.kind, page, s))
    from = k + 1
  }
}
const boxAt = (page, into) => {
  const box = made('div')
  box.style.cssText = `position:absolute; left:${page * pageW + margin.left}px; top:0; width:${width}px;`
  into.push(box)
  return box
}
const framed = (copies, blocks) => {
  const list = copies.length === 1 && copies[0].tagName === 'DIV' && blocks?.length !== 1
    ? Array.from(copies[0].children).filter((el) => el.tagName !== 'STYLE')
    : copies
  if (!Array.isArray(blocks) || list.length !== blocks.length) return
  const all = blocks.every((block) => block?.framed)
  list.forEach((el, i) => {
    if (!blocks[i]?.framed) return
    if (blocks[i].align) el.style.textAlign = blocks[i].align
    if (!all) Object.assign(el.style, { position: 'absolute', left: '0', right: '0' })
  })
}
const lay = (els, page, at, s, into) => {
  const box = boxAt(page, into)
  const copies = els.map((el) => {
    const copy = Node.prototype.cloneNode.call(el, true)
    copy.style.display = display.get(el) ?? ''
    add(box, copy)
    return copy
  })
  framed(copies, part(at)?.drawn)
  add(body, box)
  number(box, part(at)?.fields, page, s)
  return box
}
let font
const fontOf = () => {
  if (font !== undefined) return font
  const tally = new Map()
  let seen = 0
  for (let walk = texts(flow), n = walk.nextNode(); n && seen < 200; n = walk.nextNode()) {
    const text = n.data.trim()
    if (!text || !n.parentElement) continue
    seen++
    const family = getComputedStyle(n.parentElement).fontFamily
    tally.set(family, (tally.get(family) ?? 0) + text.length)
  }
  font = ''
  for (const [family, n] of tally) if (n > (tally.get(font) ?? 0)) font = family
  return font
}
const MOST = 256
const listed = (v, most = MOST) => (Array.isArray(v) ? v.slice(0, most) : [])
const para = (p, page, s) => {
  const el = made('div')
  const size = p?.size > 0 ? p.size : 12
  el.style.cssText = `position:${p?.framed ? 'absolute; left:0; right:0' : 'relative'}; min-height:${size * 1.2}px; font-size:${size}px; line-height:1.2; white-space:pre-wrap; text-align:${p?.align ?? 'left'};`
  let seg = made('span')
  let text = ''
  const close = () => {
    seg.textContent = text
    add(el, seg)
  }
  let next = 0
  for (const bit of listed(p?.bits)) {
    if (typeof bit === 'string') text += bit
    else if (typeof bit?.field === 'string') text += value(bit.field, page, s)
    else if (bit && 'tab' in bit) {
      close()
      const stop = bit.tab ? { kind: bit.tab, at: bit.tab === 'center' ? width / 2 : bit.tab === 'right' ? width : 0 } : p?.stops?.[next++]
      seg = made('span')
      text = ''
      if (Number.isFinite(stop?.at)) {
        const shift = stop.kind === 'center' ? '-50%' : stop.kind === 'right' ? '-100%' : '0'
        seg.style.cssText = `position:absolute; top:0; left:${stop.at}px; transform:translateX(${shift}); white-space:pre;`
      } else text = ' '
    }
  }
  close()
  return el
}
const table = (t, page, s) => {
  const el = made('table')
  const widths = listed(t.widths, 32).map((w) => Math.max(0, Number(w) || 0))
  const total = widths.reduce((a, b) => a + b, 0)
  el.style.cssText = `border-collapse:collapse; table-layout:fixed; width:${total > 0 ? Math.min(total, width) : width}px;`
  if (total > 0) {
    const group = made('colgroup')
    for (const w of widths) {
      const col = made('col')
      col.style.width = `${w}px`
      add(group, col)
    }
    add(el, group)
  }
  for (const row of listed(t.rows)) {
    const tr = made('tr')
    for (const cell of listed(row, 32)) {
      const td = made('td')
      td.colSpan = cell?.span > 1 ? cell.span : 1
      td.style.cssText = 'padding:0 5.4px; vertical-align:top;'
      for (const p of listed(cell?.paras)) add(td, para(p, page, s))
      add(tr, td)
    }
    add(el, tr)
  }
  return el
}
const draw = (blocks, page, s, into) => {
  const box = boxAt(page, into)
  box.style.fontFamily = fontOf()
  box.style.color = '#000'
  const list = listed(blocks)
  for (const block of list) add(box, Array.isArray(block?.rows) ? table(block, page, s) : para(block, page, s))
  if (list.length > 0 && list.every((block) => block?.framed)) {
    box.style.minHeight = `${Math.max(...list.map((block) => (block.size > 0 ? block.size : 12) * 1.2))}px`
  }
  add(body, box)
  return box
}
for (let page = 0; page < kept; page++) {
  const s = sectionAt[page]
  const section = s === undefined ? null : plan.sections[s]
  if (!section) continue
  const which = section.first && startOf.get(s) === page ? 'first' : plan.even_odd && numbers[page] % 2 === 0 ? 'even' : 'default'
  for (const [kind, found, into] of [['header', headers, heads], ['footer', footers, feet]]) {
    const written = section[kind]
    if (Number.isInteger(written) && !found.has(s)) continue
    const at = section[`${kind}s`]?.[which]
    if (!Number.isInteger(at)) continue
    const box = at === written ? lay(found.get(s), page, at, s, into) : draw(part(at)?.drawn, page, s, into)
    box.style.top = `${kind === 'header' ? section.header_at : pageH - section.footer_at - box.getBoundingClientRect().height}px`
  }
}

const lines = Array.from({ length: kept }, () => [])
const tails = Array.from({ length: kept }, () => [])
const take = (n, into = lines, cap = 240) => {
  for (const span of lineSpans(n)) {
    if (span.right <= span.left || span.bottom <= span.top) continue
    const x = span.left + sx
    const page = Math.floor(x / pageW)
    if (page < 0 || page >= into.length || into[page].length >= cap) continue
    const line = [(x - page * pageW) / pageW, (span.top + sy) / pageH, (span.right - span.left) / pageW, (span.bottom - span.top) / pageH, span.text]
    into[page].push(into === tails ? [...line, 1] : line)
  }
}
const takeAll = (boxes, into, cap) => {
  for (const box of boxes) {
    for (let walk = texts(box), n = walk.nextNode(); n; n = walk.nextNode()) {
      if (n.data.trim() && !closest(n.parentElement, 'style, script')) take(n, into, cap)
    }
  }
}
takeAll(heads)
const whole = range()
const started = performance.now()
for (let walk = texts(flow), n = walk.nextNode(); n && performance.now() - started < 8000; n = walk.nextNode()) {
  if (!n.data.trim() || closest(n.parentElement, 'style, script')) continue
  whole.selectNodeContents(n)
  if (whole.getBoundingClientRect().left + sx >= lines.length * pageW) break
  take(n)
}
takeAll(feet, tails, 40)
window.__wisPage = { w: pageW, h: pageH }
return JSON.stringify({ count, pages: lines.map((l, index) => ({ index, w: pageW, h: pageH, lines: l.concat(tails[index]) })) })
"""

    /// Scrolls to page `at` of a document `pages` laid out, giving its box.
    static let showPage = """
const page = window.__wisPage
window.scrollTo(at * page.w, 0)
return [at * page.w - window.scrollX, -window.scrollY, page.w, page.h]
"""
}
