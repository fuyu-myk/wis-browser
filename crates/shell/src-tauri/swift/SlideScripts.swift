// The scripts the slide renderer (`Slides.swift`) runs in each page Quick
// Look made. They run in their own content world and reach the page through
// prototypes, since its elements' names could shadow `document`'s own.

enum PageScripts {
    /// The words of a text node gathered into the lines they sit on, in
    /// the view's coordinates.
    static let lineSpans = """
const range = () => Document.prototype.createRange.call(document)
const lineSpans = (node) => {
  const out = []
  const piece = range()
  let at = 0
  for (const word of node.data.split(/(\\s+)/)) {
    const end = at + word.length
    if (word.trim()) {
      piece.setStart(node, at)
      piece.setEnd(node, end)
      const q = piece.getBoundingClientRect()
      const last = out[out.length - 1]
      if (last && Math.abs(last.top - q.top) < q.height / 2) {
        last.right = Math.max(last.right, q.right)
        last.bottom = Math.max(last.bottom, q.bottom)
        last.text += ' ' + word
      } else {
        out.push({ left: q.left, top: q.top, right: q.right, bottom: q.bottom, text: word })
      }
    }
    at = end
  }
  return out
}

"""

    /// Shrinks the text of boxes it overflows. A box whose overflow
    /// shrinking cannot help keeps its size. Then each slide's box
    /// and lines of text, as fractions.
    static let measure = lineSpans + """
const all = (sel, root = document) => Array.from((root === document ? Document : Element).prototype.querySelectorAll.call(root, sel))
const started = performance.now()
for (const box of all('div.slide div[style*="position:absolute"]')) {
  if (performance.now() - started > 3000) break
  const over = () => box.scrollHeight - box.clientHeight
  const start = over()
  if (start <= 4) continue
  const runs = all('p, span', box)
  const sizes = runs.map((r) => parseFloat(getComputedStyle(r).fontSize))
  const set = (k) => runs.forEach((r, i) => { r.style.fontSize = sizes[i] * k + 'px' })
  let k = 1
  while (over() > 4 && k > 0.55) { k -= 0.05; set(k) }
  if (over() >= start) set(1)
}
await Promise.all(all('img').map((img) => img.decode().catch(() => {})))
const pieces = (node, b) =>
  lineSpans(node).slice(0, 240).map((p) => [(p.left - b.left) / b.width, (p.top - b.top) / b.height, (p.right - p.left) / b.width, (p.bottom - p.top) / b.height, p.text])
return JSON.stringify(all('div.slide').map((slide, index) => {
  const b = slide.getBoundingClientRect()
  const lines = []
  const walk = Document.prototype.createTreeWalker.call(document, slide, NodeFilter.SHOW_TEXT)
  for (let n = walk.nextNode(); n && lines.length < 240; n = walk.nextNode()) {
    if (n.data.trim()) for (const piece of pieces(n, b)) lines.push(piece)
  }
  return { index, w: b.width, h: b.height, lines }
}))
"""

    /// Finds a slide's animated parts: by their place, a drawn shape by its
    /// middle, else by their text; a paragraph is its shape's n-th `p`, and
    /// a shape Wis drew takes its text along. Gives the targets found, and
    /// keeps the parts for `staging`. Reaches the page only through prototypes.
    static let find = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const slide = Document.prototype.querySelectorAll.call(document, 'div.slide')[at]
const b = Element.prototype.getBoundingClientRect.call(slide)
const flat = (t) => (t || '').replace(/\\s+/g, '')
const tops = Array.from(get(Element.prototype, 'children', slide)).map((el) => {
  const r = Element.prototype.getBoundingClientRect.call(el)
  return { el, x: r.left - b.left, y: r.top - b.top, w: r.width, h: r.height, text: flat(get(Node.prototype, 'textContent', el)) }
})
const near = (a, c) => Math.abs(a - c) <= 2.5
const claimed = new Set()
const shapes = new Map()
const found = []
JSON.parse(targets).forEach((t, i) => {
  let held = shapes.get(t.shape)
  if (held === undefined) {
    const free = tops.filter((c) => !claimed.has(c))
    if (t.at) {
      const [x, y, w, h] = [t.at[0] * b.width, t.at[1] * b.height, t.at[2] * b.width, t.at[3] * b.height]
      held = free.find((c) => near(c.x, x) && near(c.y, y) && near(c.w, w) && near(c.h, h))
        ?? free.find((c) => Math.abs(c.x + c.w / 2 - x - w / 2) <= 3 && Math.abs(c.y + c.h / 2 - y - h / 2) <= 3
          && c.w >= w && c.w - w <= 50 && c.h >= h && c.h - h <= 50)
    }
    const text = flat(t.text.join(''))
    if (!held && text) held = free.find((c) => c.text === text)
    shapes.set(t.shape, held ?? null)
    if (held) claimed.add(held)
  }
  if (!held) return
  const holders = [held.el, ...(window.__wisWords?.get(held.el) ?? [])]
  const parts = t.paras
    ? holders.flatMap((h) => Array.from(Element.prototype.querySelectorAll.call(h, 'p'))).slice(t.paras[0], t.paras[1] + 1)
    : holders
  if (parts.length === 0) return
  found.push({ target: i, parts, paragraph: Boolean(t.paras), el: held.el, slide })
})
window.__wisParts = found
return found.map((f) => f.target)
"""

    /// Shows the page as `mode` asks: `base` hides every part found, `part`
    /// shows part `index` alone over a clear ground, anything else resets.
    static let staging = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const classes = (el) => get(Element.prototype, 'classList', el)
const pick = (sel) => Document.prototype.querySelector.call(document, sel)
if (!Document.prototype.getElementById.call(document, 'wis-build-style')) {
  const style = Document.prototype.createElement.call(document, 'style')
  style.id = 'wis-build-style'
  style.textContent = '.wis-hide{visibility:hidden!important}.wis-show{visibility:visible!important}.wis-clear{background:transparent!important}'
  Node.prototype.appendChild.call(pick('head') ?? pick('html'), style)
}
for (const el of Array.from(Document.prototype.querySelectorAll.call(document, '.wis-hide, .wis-show, .wis-clear'))) {
  classes(el).remove('wis-hide', 'wis-show', 'wis-clear')
}
const parts = window.__wisParts ?? []
if (mode === 'base') {
  for (const f of parts) for (const p of f.parts) classes(p).add('wis-hide')
} else if (mode === 'part' && parts[index]) {
  const f = parts[index]
  for (const el of [pick('html'), pick('body'), f.slide]) if (el) classes(el).add('wis-clear')
  for (const el of Array.from(get(Element.prototype, 'children', f.slide))) classes(el).add('wis-hide')
  for (const other of Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))) {
    if (other !== f.slide) classes(other).add('wis-hide')
  }
  if (f.paragraph) {
    for (const p of f.parts) classes(p).add('wis-show')
  } else {
    for (const p of f.parts) {
      classes(p).remove('wis-hide')
      classes(p).add('wis-show')
    }
    for (const other of parts) if (other.paragraph && other.el === f.el) for (const p of other.parts) classes(p).add('wis-hide')
  }
}
return true
"""

    /// Stretches the pictures that fill shapes, which Quick Look draws tiled at
    /// their own size, at the places the file gives, when the page has the
    /// slides the file shows.
    static let stretching = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const slides = Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))
if (slides.length !== shown) return 0
const near = (a, c) => Math.abs(a - c) <= 2.5
let done = 0
JSON.parse(fills).forEach((places, at) => {
  const slide = slides[at]
  if (!slide || places.length === 0) return
  const b = Element.prototype.getBoundingClientRect.call(slide)
  for (const el of Array.from(get(Element.prototype, 'children', slide))) {
    if (getComputedStyle(el).backgroundImage === 'none') continue
    const r = Element.prototype.getBoundingClientRect.call(el)
    const fits = ([x, y, w, h]) => near(r.left - b.left, x * b.width) && near(r.top - b.top, y * b.height)
      && near(r.width, w * b.width) && near(r.height, h * b.height)
    if (!places.some(fits)) continue
    CSSStyleDeclaration.prototype.setProperty.call(get(HTMLElement.prototype, 'style', el), 'background-size', '100% 100%', 'important')
    done += 1
  }
})
return done
"""

    /// Lays a Word document Quick Look made out in pages, one column each:
    /// its margins are its section's padding, its pages `height` tall when
    /// the file gives that for the width Quick Look used (`pageWidth`), else
    /// as tall as that width suggests, and Word's page breaks start a new
    /// one. Then how many there are, and each of the first `max` pages' size
    /// and lines of text as fractions; null when the page makes no sense.
    static let pages = lineSpans + """
const query = (sel) => Document.prototype.querySelector.call(document, sel)
const made = (tag) => Document.prototype.createElement.call(document, tag)
const closest = (node, sel) => (node ? Element.prototype.closest.call(node, sel) : null)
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
if (width < 72 || !side(pageW) || !side(pageH) || margin.top + margin.bottom > pageH - 72) return null
const columnH = pageH - margin.top - margin.bottom
const flow = made('div')
flow.style.cssText = `position:absolute; left:${margin.left}px; top:${margin.top}px; width:${width}px; height:${columnH}px; column-width:${width}px; column-gap:${margin.left + margin.right}px; column-fill:auto;`
sections.forEach((section, i) => {
  for (const [name, value] of [['padding', '0'], ['min-height', '0'], ['width', 'auto'], ['overflow', 'visible'], ['position', 'static']]) {
    section.style.setProperty(name, value, 'important')
  }
  if (i > 0) section.style.breakBefore = 'column'
  Node.prototype.appendChild.call(flow, section)
})
body.style.margin = '0'
Node.prototype.appendChild.call(body, flow)
const sheet = made('style')
sheet.textContent = `img { max-width: 100%; max-height: ${columnH}px; object-fit: contain; }`
Node.prototype.appendChild.call(query('head') ?? body, sheet)
const texts = () => Document.prototype.createTreeWalker.call(document, flow, NodeFilter.SHOW_TEXT)
const filled = (r, block) => r.toString().trim() !== '' ||
  Array.from(Element.prototype.querySelectorAll.call(block, 'img, svg, table, canvas, object, embed, video')).some((el) => r.intersectsNode(el))
for (let walk = texts(), n = walk.nextNode(); n; n = walk.nextNode()) {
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
  block?.style.setProperty(lead ? 'break-after' : 'break-before', 'column')
}
await Promise.all(Array.from(Document.prototype.querySelectorAll.call(document, 'img')).map((img) => img.decode().catch(() => {})))
const sx = window.scrollX, sy = window.scrollY
const end = made('div')
Node.prototype.appendChild.call(flow, end)
const mark = end.getBoundingClientRect()
const placed = mark.left !== 0 || mark.top !== 0 || mark.width !== 0
const count = Math.max(1, placed ? Math.floor((mark.left + sx) / pageW) + 1 : Math.round((flow.scrollWidth + margin.left + margin.right) / pageW))
query('html').style.minWidth = `${count * pageW + 40}px`
const lines = Array.from({ length: Math.min(count, max) }, () => [])
const whole = range()
const started = performance.now()
for (let walk = texts(), n = walk.nextNode(); n && performance.now() - started < 8000; n = walk.nextNode()) {
  if (!n.data.trim() || closest(n.parentElement, 'style, script')) continue
  whole.selectNodeContents(n)
  if (whole.getBoundingClientRect().left + sx >= lines.length * pageW) break
  for (const span of lineSpans(n)) {
    if (span.right <= span.left || span.bottom <= span.top) continue
    const x = span.left + sx
    const page = Math.floor(x / pageW)
    if (page < 0 || page >= lines.length || lines[page].length >= 240) continue
    lines[page].push([(x - page * pageW) / pageW, (span.top + sy) / pageH, (span.right - span.left) / pageW, (span.bottom - span.top) / pageH, span.text])
  }
}
window.__wisPage = { w: pageW, h: pageH }
return JSON.stringify({ count, pages: lines.map((l, index) => ({ index, w: pageW, h: pageH, lines: l })) })
"""

    /// Scrolls to page `at` of a document `pages` laid out, giving its box.
    static let showPage = """
const page = window.__wisPage
window.scrollTo(at * page.w, 0)
return [at * page.w - window.scrollX, -window.scrollY, page.w, page.h]
"""

    /// Scrolls slide `at` to the top and gives its box in the view.
    static let show = """
const slide = Document.prototype.querySelectorAll.call(document, 'div.slide')[at]
window.scrollTo(0, slide.offsetTop)
const b = slide.getBoundingClientRect()
return [b.left, b.top, b.width, b.height]
"""

    /// Shared by the scripts that draw shapes: page access through prototypes
    /// only, and `figure`, which draws a shape's geometry into its box as one SVG
    /// in thousandths of the slide's width. `place` sets a box at its place in a
    /// slide `W` by `H` px, less the offset of what holds it.
    static let figures = """
const get = (proto, name, el) => Object.getOwnPropertyDescriptor(proto, name).get.call(el)
const SVG = 'http://www.w3.org/2000/svg'
const make = (tag) => Document.prototype.createElement.call(document, tag)
const vector = (tag) => Document.prototype.createElementNS.call(document, SVG, tag)
const attr = (el, name, value) => Element.prototype.setAttribute.call(el, name, String(value))
const add = (parent, child) => Node.prototype.appendChild.call(parent, child)
const say = (el, value) => Object.getOwnPropertyDescriptor(Node.prototype, 'textContent').set.call(el, value)
const css = (el, props, proto = HTMLElement.prototype) => {
  const style = get(proto, 'style', el)
  for (const [name, value] of Object.entries(props)) CSSStyleDeclaration.prototype.setProperty.call(style, name, String(value))
}
const px = (n) => `${n}px`
const DASHES = { dot: [1, 3], sysDot: [1, 1], dash: [4, 3], sysDash: [3, 1], lgDash: [8, 3], dashDot: [4, 3, 1, 3], sysDashDot: [3, 1, 1, 1], lgDashDot: [8, 3, 1, 3], lgDashDotDot: [8, 3, 1, 3, 1, 3], sysDashDotDot: [3, 1, 1, 1, 1, 1] }
const prefix = `wis-${Math.random().toString(36).slice(2, 10)}`
let tints = 0
const place = (el, [x, y, w, h], rot, flipH, flipV, W, H, fx = 0, fy = 0) => {
  css(el, { position: 'absolute', left: px(x * W - fx), top: px(y * H - fy), width: px(w * W), height: px(h * H), 'box-sizing': 'border-box' })
  const turns = [rot ? `rotate(${rot}deg)` : '', flipH || flipV ? `scale(${flipH ? -1 : 1}, ${flipV ? -1 : 1})` : ''].filter(Boolean)
  if (turns.length) css(el, { transform: turns.join(' ') })
}
const tint = (svg, fill) => {
  if (!fill) return 'none'
  if (fill.kind === 'solid') return fill.color
  const id = `${prefix}-${tints += 1}`
  const grad = vector(fill.kind === 'radial' ? 'radialGradient' : 'linearGradient')
  attr(grad, 'id', id)
  if (fill.kind === 'linear') {
    const a = fill.angle * Math.PI / 180
    const [dx, dy] = [Math.sin(a) / 2, -Math.cos(a) / 2]
    attr(grad, 'x1', 0.5 - dx)
    attr(grad, 'y1', 0.5 - dy)
    attr(grad, 'x2', 0.5 + dx)
    attr(grad, 'y2', 0.5 + dy)
  }
  for (const [at, color] of fill.stops) {
    const stop = vector('stop')
    attr(stop, 'offset', at)
    attr(stop, 'stop-color', color)
    add(grad, stop)
  }
  const defs = vector('defs')
  add(defs, grad)
  add(svg, defs)
  return `url(#${id})`
}
const figure = (box, s, W, H) => {
  if (s.geom.kind === 'none') return
  const line = s.line
  const scale = W / 1000
  const [w, h] = [s.at[2] * 1000, s.at[3] * H / scale]
  const svg = vector('svg')
  css(svg, { position: 'absolute', left: '0', top: '0', width: px(Math.max(1, s.at[2] * W)), height: px(Math.max(1, s.at[3] * H)), overflow: 'visible' }, SVGElement.prototype)
  const g = vector('g')
  attr(g, 'transform', `scale(${scale})`)
  add(svg, g)
  const filled = tint(svg, s.fill)
  const width = line ? Math.max(line.width * 1000, 0.5 / scale) : 0
  const draw = (el, closed, stroked = true) => {
    attr(el, 'fill', closed ? filled : 'none')
    attr(el, 'stroke', line && stroked ? line.color : 'none')
    if (line && stroked) {
      attr(el, 'stroke-width', width)
      const dash = DASHES[line.dash]
      const capped = line.cap === 'round' || line.cap === 'square'
      const length = (n, i) => i % 2 === 0 ? (capped ? Math.max(0.001, n * width - width) : n * width) : (capped ? n * width + width : n * width)
      if (dash) attr(el, 'stroke-dasharray', dash.map(length).join(' '))
      if (line.cap) attr(el, 'stroke-linecap', line.cap)
      if (line.join) attr(el, 'stroke-linejoin', line.join)
    }
    add(g, el)
  }
  if (s.geom.kind === 'ellipse') {
    const e = vector('ellipse')
    for (const [name, value] of [['cx', w / 2], ['cy', h / 2], ['rx', w / 2], ['ry', h / 2]]) attr(e, name, value)
    draw(e, true)
  } else if (s.geom.kind === 'box') {
    const r = vector('rect')
    for (const [name, value] of [['width', w], ['height', h], ['rx', s.geom.radius * 1000], ['ry', s.geom.radius * 1000]]) attr(r, name, value)
    draw(r, true)
  } else if (s.geom.kind === 'polygon') {
    const p = vector('polygon')
    attr(p, 'points', s.geom.points.map(([x, y]) => `${x * w},${y * h}`).join(' '))
    draw(p, true)
  } else if (s.geom.kind === 'path') {
    for (const piece of s.geom.paths) {
      const p = vector('path')
      attr(p, 'd', piece.d)
      draw(p, piece.filled, piece.stroked !== false)
    }
  }
  for (const end of line?.ends ?? []) {
    const tip = vector('path')
    attr(tip, 'd', end.d)
    attr(tip, 'fill', end.filled ? line.color : 'none')
    if (!end.filled) {
      attr(tip, 'stroke', line.color)
      attr(tip, 'stroke-width', width)
    }
    add(g, tip)
  }
  add(box, svg)
}

"""

    /// Draws the diagrams Quick Look left as an empty frame from the copy the
    /// file keeps of them as plain shapes, inside the frame.
    static let drawing = figures + """
const slides = Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))
if (slides.length !== shown) return 0
const started = performance.now()
const near = (a, c) => Math.abs(a - c) <= 2.5
const blank = (el) => get(Element.prototype, 'children', el).length === 0 && get(Node.prototype, 'textContent', el).trim() === ''
const clear = (el) => {
  const style = getComputedStyle(el)
  return style.backgroundImage === 'none' && (style.backgroundColor === 'transparent' || style.backgroundColor === 'rgba(0, 0, 0, 0)')
}
let drawn = 0
JSON.parse(diagrams).forEach((list, at) => {
  const slide = slides[at]
  if (!slide || list.length === 0) return
  const b = Element.prototype.getBoundingClientRect.call(slide)
  const [W, H] = [b.width, b.height]
  const kids = Array.from(get(Element.prototype, 'children', slide)).map((el) => ({ el, r: Element.prototype.getBoundingClientRect.call(el) }))
  for (const d of list) {
    if (performance.now() - started > 5000) return
    const here = kids.filter(({ r }) => near(r.left - b.left, d.at[0] * W) && near(r.top - b.top, d.at[1] * H)
      && near(r.width, d.at[2] * W) && near(r.height, d.at[3] * H))
    if (here.some(({ el }) => !blank(el))) continue
    const found = here.find(({ el }) => clear(el))
    if (!found) continue
    const frame = found.el
    const [fx, fy] = [found.r.left - b.left, found.r.top - b.top]
    for (const s of d.shapes) {
      const box = make('div')
      place(box, s.at, s.rot, s.flipH, s.flipV, W, H, fx, fy)
      figure(box, s, W, H)
      add(frame, box)
      if (s.text) {
        const t = s.text
        const words = make('div')
        place(words, t.at, t.rot ?? 0, false, false, W, H, fx, fy)
        const [left, top, right, bottom] = t.insets.map((n) => px(n * W))
        css(words, {
          display: 'flex', 'flex-direction': 'column', overflow: 'visible', padding: `${top} ${right} ${bottom} ${left}`,
          'justify-content': t.anchor === 'ctr' ? 'center' : t.anchor === 'b' ? 'flex-end' : 'flex-start',
        })
        for (const para of t.paras) {
          const p = make('p')
          const size = (para.runs[0]?.size ?? 0.02) * W
          css(p, { margin: '0', 'font-size': px(size), 'text-align': para.align, 'line-height': String(para.line * 1.2), 'white-space': 'pre-wrap', 'margin-top': `${para.before}em`, 'margin-bottom': `${para.after}em` })
          for (const run of para.runs) {
            const span = make('span')
            say(span, run.text)
            css(span, { 'font-size': px(run.size * W), color: run.color, 'font-weight': run.bold ? '700' : '400', 'font-style': run.italic ? 'italic' : 'normal' })
            if (run.font) css(span, { 'font-family': JSON.stringify(run.font) })
            if (run.underline) css(span, { 'text-decoration': 'underline' })
            add(p, span)
          }
          add(words, p)
        }
        add(frame, words)
      }
      drawn += 1
    }
  }
})
return drawn
"""

    /// Pairs a slide's elements with the page's top-level elements, from their
    /// boxes alone. Each element's box is found once, turned elements by the
    /// box that holds them. Elements take the PDF picture on their middle at
    /// their size plus Quick Look's padding, nearest pairs first, then in
    /// stacking order. Gives, per element, the PDF taken and the element held,
    /// as indexes into `tops` or -1.
    static let matching = """
const pair = (list, tops, W, H) => {
  const scale = W / 1000
  const bounds = list.map((e) => {
    const [x, y, w, h] = [e.at[0] * W, e.at[1] * H, e.at[2] * W, e.at[3] * H]
    const a = (e.rot ?? 0) * Math.PI / 180
    const [c, s] = [Math.abs(Math.cos(a)), Math.abs(Math.sin(a))]
    return { x, y, w, h, cx: x + w / 2, cy: y + h / 2, bw: w * c + h * s, bh: w * s + h * c }
  })
  const near = (a, c) => Math.abs(a - c) <= 2.5
  const gap = (t, k) => Math.hypot(t.x + t.w / 2 - k.cx, t.y + t.h / 2 - k.cy)
  const fits = (t, e, k) => {
    const slack = 4.5 + (e.line?.reach ?? 0) * scale
    return Math.abs(t.x + t.w / 2 - k.cx) <= slack && Math.abs(t.y + t.h / 2 - k.cy) <= slack
      && t.w >= k.bw - 2 && t.w <= k.bw + 70 + 2 * slack && t.h >= k.bh - 2 && t.h <= k.bh + 70 + 2 * slack
  }
  const overlaps = (t, k) => {
    const [ax, ay, aw, ah] = [t.x + 20, t.y + 20, Math.max(0, t.w - 40), Math.max(0, t.h - 40)]
    const [bx, by] = [k.cx - k.bw / 2, k.cy - k.bh / 2]
    const inside = Math.max(0, Math.min(ax + aw, bx + k.bw) - Math.max(ax, bx)) * Math.max(0, Math.min(ay + ah, by + k.bh) - Math.max(ay, by))
    const all = aw * ah + k.bw * k.bh - inside
    return all > 0 && inside / all >= 0.75
  }
  const sits = (t, k) => Math.abs(t.x + t.w / 2 - k.cx) <= 3 && Math.abs(t.y + t.h / 2 - k.cy) <= 3
    && ((near(t.w, k.w) && near(t.h, k.h)) || (near(t.w, k.bw) && near(t.h, k.bh)))
  const exact = (t, k) => near(t.x, k.x) && near(t.y, k.y) && near(t.w, k.w) && near(t.h, k.h)
  const order = list.map((_, i) => i).sort((i, j) => Number(Boolean(list[j].behind)) - Number(Boolean(list[i].behind)))
  const pdf = list.map(() => -1)
  const held = list.map(() => -1)
  const taken = new Set()
  const kept = (e) => !e.geom && !e.file
  const tier = (e) => e.behind ? 0 : e.geom ? 1 : 2
  const rank = []
  order.forEach((i, r) => { rank[i] = r })
  const assign = (members, test, into) => {
    const pairs = []
    for (const i of members) {
      tops.forEach((t, n) => {
        if (!taken.has(n) && test(i, t)) pairs.push([Math.round(gap(t, bounds[i]) * 2) / 2, tier(list[i]), rank[i], n, i])
      })
    }
    pairs.sort((a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2] || a[3] - b[3])
    for (const [, , , n, i] of pairs) {
      if (into[i] >= 0 || taken.has(n)) continue
      into[i] = n
      taken.add(n)
    }
  }
  assign(order.filter((i) => !list[i].file), (i, t) => t.pdf && fits(t, list[i], bounds[i]), pdf)
  assign(order.filter((i) => kept(list[i]) && pdf[i] < 0), (i, t) => t.pdf && overlaps(t, bounds[i]), pdf)
  assign(order.filter((i) => list[i].file), (i, t) => !t.pdf && sits(t, bounds[i]), held)
  assign(order.filter((i) => kept(list[i]) && pdf[i] < 0), (i, t) => !t.pdf && exact(t, bounds[i]), held)
  return { pdf, held, bounds, order }
}

"""

    /// Draws each slide's own shapes in place of the PDF pictures Quick Look
    /// made, and draws those it left out.
    static let shaping = figures + matching + """
const slides = Array.from(Document.prototype.querySelectorAll.call(document, 'div.slide'))
if (slides.length !== shown) return 0
const started = performance.now()
const late = () => performance.now() - started > 8000
const kids = (el) => Array.from(get(Element.prototype, 'children', el))
const box = (el) => Element.prototype.getBoundingClientRect.call(el)
const named = (el) => get(Element.prototype, 'localName', el)
const source = (el) => named(el) === 'img' ? Element.prototype.getAttribute.call(el, 'src') ?? '' : ''
const drawnByQuickLook = (el) => /\\.pdf$/i.test(source(el))
const before = (el) => get(Element.prototype, 'previousElementSibling', el)
const after = (el) => get(Element.prototype, 'nextElementSibling', el)
const wordy = (el) => get(Node.prototype, 'textContent', el).trim() !== ''
const backdrop = (el) => {
  const url = getComputedStyle(el).backgroundImage
  const found = /([^/"'()]+)["']?\\)\\s*$/.exec(url)
  return url === 'none' || !found ? '' : found[1]
}
const inner = (el) => named(el) === 'img' ? null : Element.prototype.querySelector.call(el, 'img')
const uses = new Map()
const use = (name) => { if (name) uses.set(name, (uses.get(name) ?? 0) + 1) }
for (const slide of slides) {
  for (const el of kids(slide)) use(source(el) || backdrop(el))
  for (const img of Array.from(Element.prototype.querySelectorAll.call(slide, ':scope > * img'))) use(Element.prototype.getAttribute.call(img, 'src') ?? '')
}
const work = []
const owned = new Set()
JSON.parse(shapes).forEach((list, at) => {
  const slide = slides[at]
  if (!slide || list.length === 0 || late()) return
  try {
    const b = box(slide)
    const tops = kids(slide).map((el) => {
      const r = box(el)
      return { el, x: r.left - b.left, y: r.top - b.top, w: r.width, h: r.height, pdf: drawnByQuickLook(el), src: source(el) }
    })
    const paired = pair(list, tops, b.width, b.height)
    paired.pdf.forEach((n, i) => { if (n >= 0 && list[i].geom) owned.add(tops[n].src) })
    work.push({ slide, list, tops, paired, W: b.width, H: b.height })
  } catch (e) {}
})
const waits = []
const swap = (el, file, size) => {
  const target = named(el) === 'img' ? el : backdrop(el) ? null : inner(el)
  const now = target ? Element.prototype.getAttribute.call(target, 'src') ?? '' : backdrop(el)
  if (!now || now === file) return
  const loaded = target !== null && get(HTMLImageElement.prototype, 'complete', target)
  const [w, h] = loaded ? [get(HTMLImageElement.prototype, 'naturalWidth', target), get(HTMLImageElement.prototype, 'naturalHeight', target)] : [0, 0]
  const broken = loaded && w === 0
  const other = loaded && w > 0 && size !== undefined && (w !== size[0] || h !== size[1])
  if ((uses.get(now) ?? 0) < 2 && !broken && !other) return
  if (target) attr(target, 'src', file)
  else CSSStyleDeclaration.prototype.setProperty.call(get(HTMLElement.prototype, 'style', el), 'background-image', `url("${file}")`)
  const probe = make('img')
  attr(probe, 'src', file)
  waits.push(HTMLImageElement.prototype.decode.call(probe).catch(() => {}))
}
const words = window.__wisWords ?? (window.__wisWords = new Map())
let drawn = 0
for (const { slide, list, tops, paired, W, H } of work) {
  if (late()) break
  try {
    const rects = new Map(tops.map((t) => [t.el, t]))
    const marks = new Set()
    for (const n of [...paired.pdf, ...paired.held]) if (n >= 0) marks.add(tops[n].el)
    const ours = new Set()
    const free = (o) => o !== null && !marks.has(o) && !ours.has(o) && !(rects.get(o)?.pdf)
    const inside = (o, k) => {
      const t = rects.get(o)
      return t !== undefined && t.x >= k.cx - k.bw / 2 - 3 && t.y >= k.cy - k.bh / 2 - 3
        && t.x + t.w <= k.cx + k.bw / 2 + 3 && t.y + t.h <= k.cy + k.bh / 2 + 3
    }
    const boxes = list.map((e, j) => !e.geom && !e.file && !e.behind && e.words ? j : -1).filter((j) => j >= 0)
    const others = (o, i) => {
      const t = rects.get(o)
      const [cx, cy] = [t.x + t.w / 2, t.y + t.h / 2]
      return boxes.some((j) => j !== i && Math.abs(cx - paired.bounds[j].cx) <= paired.bounds[j].bw / 2
        && Math.abs(cy - paired.bounds[j].cy) <= paired.bounds[j].bh / 2)
    }
    const own = (o, k, i) => free(o) && inside(o, k) && wordy(o) && !others(o, i)
    const textOf = (el, k, i) => {
      const back = []
      const ahead = []
      for (let o = before(el); o !== null && own(o, k, i); o = before(o)) back.unshift(o)
      for (let o = after(el); o !== null && own(o, k, i); o = after(o)) ahead.push(o)
      return { back, all: [...back, ...ahead] }
    }
    let anchor = null
    for (const i of paired.order) {
      if (late()) break
      const e = list[i]
      const k = paired.bounds[i]
      const n = paired.pdf[i]
      const m = paired.held[i]
      if (e.file) {
        if (m >= 0) {
          anchor = tops[m].el
          swap(anchor, e.file, e.size)
        }
        continue
      }
      if (!e.geom) {
        if (n >= 0) {
          const el = tops[n].el
          const { back } = e.words ? textOf(el, k, i) : { back: [] }
          if (back.length) Node.prototype.insertBefore.call(slide, el, back[0])
          anchor = el
        } else if (m >= 0) {
          anchor = tops[m].el
        }
        continue
      }
      const shape = make('div')
      place(shape, e.at, e.rot, e.flipH, e.flipV, W, H)
      figure(shape, e, W, H)
      ours.add(shape)
      if (n >= 0) {
        const el = tops[n].el
        const text = e.words ? textOf(el, k, i) : { back: [], all: [] }
        Node.prototype.insertBefore.call(slide, shape, text.back[0] ?? el)
        Element.prototype.remove.call(el)
        if (text.all.length) words.set(shape, text.all)
      } else {
        const text = e.words ? tops.filter((t) => !t.pdf && own(t.el, k, i)).map((t) => t.el) : []
        const at = anchor ?? get(Element.prototype, 'firstElementChild', slide)
        if (text.length) Node.prototype.insertBefore.call(slide, shape, text[0])
        else if (at) Element.prototype.after.call(at, shape)
        else add(slide, shape)
        if (text.length) words.set(shape, text)
      }
      anchor = shape
      drawn += 1
    }
    for (const t of tops) {
      if (t.pdf && !marks.has(t.el) && owned.has(t.src) && get(Node.prototype, 'isConnected', t.el)) Element.prototype.remove.call(t.el)
    }
  } catch (e) {}
}
await Promise.race([Promise.all(waits), new Promise((done) => setTimeout(done, 3000))])
return drawn
"""
}
