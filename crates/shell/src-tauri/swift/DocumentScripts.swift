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
        display.set(el, el.style.display)
        el.style.display = 'none'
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
    })
  }
}

const texts = (root) => Document.prototype.createTreeWalker.call(document, root, NodeFilter.SHOW_TEXT)
const filled = (r, block) => r.toString().trim() !== '' ||
  Array.from(Element.prototype.querySelectorAll.call(block, 'img, svg, table, canvas, object, embed, video')).some((el) => r.intersectsNode(el))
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
await Promise.all(Array.from(Document.prototype.querySelectorAll.call(document, 'img')).map((img) => img.decode().catch(() => {})))
const sx = window.scrollX, sy = window.scrollY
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
const startOf = new Map(placed.length > 0 ? [[0, 0]] : [])
for (const [el, s] of placed) {
  const page = pageOf(el)
  if (page < 0 || page >= kept) continue
  if (!startOf.has(s)) startOf.set(s, page)
  if (sectionOf[page] === undefined) sectionOf[page] = s
}
const heads = []
const feet = []
const number = (box, fields, page) => {
  const nodes = []
  for (let walk = texts(box), n = walk.nextNode(); n; n = walk.nextNode()) nodes.push(n)
  let from = 0
  for (const field of fields ?? []) {
    const shown = String(field.shown).trim()
    const k = nodes.findIndex((n, i) => i >= from && n.data.trim() === shown)
    if (k < 0) continue
    nodes[k].data = nodes[k].data.replace(shown, String(field.kind === 'page' ? page + 1 : count))
    from = k + 1
  }
}
const lay = (els, page, top, fields, into) => {
  const box = made('div')
  box.style.cssText = `position:absolute; left:${page * pageW + margin.left}px; top:${top}px; width:${width}px;`
  for (const el of els) {
    const copy = Node.prototype.cloneNode.call(el, true)
    copy.style.display = display.get(el) ?? ''
    add(box, copy)
  }
  add(body, box)
  number(box, fields, page)
  into.push(box)
  return box
}
let current = placed.length > 0 ? 0 : undefined
for (let page = 0; page < kept; page++) {
  current = sectionOf[page] ?? current
  const section = current === undefined ? null : plan.sections[current]
  if (!section || (section.first && startOf.get(current) !== page)) continue
  const head = headers.get(current)
  if (head) lay(head, page, section.header_at, part(section.header)?.fields, heads)
  const foot = footers.get(current)
  if (foot) {
    const box = lay(foot, page, 0, part(section.footer)?.fields, feet)
    box.style.top = `${pageH - section.footer_at - box.getBoundingClientRect().height}px`
  }
}

const lines = Array.from({ length: kept }, () => [])
const take = (n) => {
  for (const span of lineSpans(n)) {
    if (span.right <= span.left || span.bottom <= span.top) continue
    const x = span.left + sx
    const page = Math.floor(x / pageW)
    if (page < 0 || page >= lines.length || lines[page].length >= 240) continue
    lines[page].push([(x - page * pageW) / pageW, (span.top + sy) / pageH, (span.right - span.left) / pageW, (span.bottom - span.top) / pageH, span.text])
  }
}
const takeAll = (boxes) => {
  for (const box of boxes) {
    for (let walk = texts(box), n = walk.nextNode(); n; n = walk.nextNode()) {
      if (n.data.trim() && !closest(n.parentElement, 'style, script')) take(n)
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
takeAll(feet)
window.__wisPage = { w: pageW, h: pageH }
return JSON.stringify({ count, pages: lines.map((l, index) => ({ index, w: pageW, h: pageH, lines: l })) })
"""

    /// Scrolls to page `at` of a document `pages` laid out, giving its box.
    static let showPage = """
const page = window.__wisPage
window.scrollTo(at * page.w, 0)
return [at * page.w - window.scrollX, -window.scrollY, page.w, page.h]
"""
}
