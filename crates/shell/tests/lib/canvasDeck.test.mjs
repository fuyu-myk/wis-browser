// Decks: slides opened from a PDF, read back from a stored canvas (`features/canvas/lib/canvasDeck.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import { emptyDoc, parseDoc } from '../../src/features/canvas/lib/canvas.ts'
import {
  deckCard,
  deckFromReply,
  deckHeight,
  deckImageIds,
  deckKind,
  deckStep,
  deckUnit,
  flipDeck,
  isDeckFile,
  MAX_NOTES,
  MAX_SLIDES,
  readDeck,
  setSlideMarks,
  setSlideNotes,
  shownSlide,
  slidesNeedFull,
  stepDeck,
} from '../../src/features/canvas/lib/canvasDeck.ts'

const id = (n) => String(n).padStart(32, 'a')
const slide = (n, extra = {}) => ({ image: { id: id(n), w: 2048, h: 1152 }, ...extra })
const deck = (count, extra = {}) => ({ slides: Array.from({ length: count }, (_, i) => slide(i)), ...extra })

function docWith(card) {
  return { ...emptyDoc(), cards: [card] }
}

describe('reading a stored deck', () => {
  test('keeps slides, their lines and notes, and the slide shown', () => {
    const read = readDeck({
      slides: [slide(1, { lines: [[0.1, 0.2, 0.5, 0.05, 'Title']], notes: 'Say hello' }), slide(2)],
      at: 1,
      total: 9,
    })
    assert.deepEqual(read, {
      slides: [slide(1, { lines: [[0.1, 0.2, 0.5, 0.05, 'Title']], notes: 'Say hello' }), slide(2)],
      at: 1,
      total: 9,
    })
  })

  test('drops what does not hold together', () => {
    const read = readDeck({
      slides: [
        { image: { id: 'nope', w: 1, h: 1 } },
        slide(3, {
          lines: [[0.1, 0.1, 0.1, 0.1, 'ok'], [0.1, 'x', 0.1, 0.1, 'bad'], [2, -1, 0.5, 0.5, 'clamped'], 'junk'],
          notes: 'n'.repeat(MAX_NOTES + 5),
        }),
      ],
      at: 7,
      total: -3,
    })
    assert.equal(read.slides.length, 1)
    assert.deepEqual(read.slides[0].lines, [
      [0.1, 0.1, 0.1, 0.1, 'ok'],
      [1, 0, 0.5, 0.5, 'clamped'],
    ])
    assert.equal(read.slides[0].notes.length, MAX_NOTES)
    assert.equal(read.at, 0)
    assert.equal(read.total, undefined)
  })

  test('cuts long notes between characters, as Rust counts them', () => {
    const notes = '😀'.repeat(MAX_NOTES + 3)
    const read = readDeck({ slides: [slide(1, { notes })] })
    assert.equal(Array.from(read.slides[0].notes).length, MAX_NOTES)
    assert.equal(read.slides[0].notes, '😀'.repeat(MAX_NOTES))
    const doc = docWith(deckCard('d', { x: 0, y: 0 }, 'Deck', deck(1)))
    assert.equal(setSlideNotes(doc, 'd', 0, notes).cards[0].deck.slides[0].notes, '😀'.repeat(MAX_NOTES))
  })

  test('is nothing without a slide, and keeps at most the slide limit', () => {
    assert.equal(readDeck({ slides: [] }), null)
    assert.equal(readDeck('deck'), null)
    assert.equal(readDeck(deck(MAX_SLIDES + 4)).slides.length, MAX_SLIDES)
  })

  test('keeps highlights on a slide with text, sorted and joined', () => {
    const lines = [[0.1, 0.2, 0.5, 0.05, 'Title text']]
    const read = readDeck({
      slides: [slide(1, { lines, marks: [[0, 6, 0, 10], [0, 0, 0, 3], [0, 2, 0, 5]] }), slide(2, { marks: [[0, 0, 0, 1]] })],
    })
    assert.deepEqual(read.slides[0].marks, [
      [0, 0, 0, 5],
      [0, 6, 0, 10],
    ])
    assert.equal('marks' in read.slides[1], false)
    assert.equal('marks' in readDeck({ slides: [slide(1, { lines, marks: [[0, 9, 0, 40]] })] }).slides[0], false)
  })

  test('survives a saved canvas as a card with its own height', () => {
    const card = { id: 'd1', x: 1, y: 2, w: 700, h: 480, text: 'Q3 review', kind: 'deck', deck: deck(2) }
    const doc = parseDoc(JSON.stringify({ ...emptyDoc(), cards: [card, { ...card, id: 'd2', deck: { slides: [] } }] }))
    assert.equal(doc.cards.length, 1)
    assert.deepEqual(doc.cards[0], card)
  })
})

describe('a slide’s transition', () => {
  const read = (transition) => readDeck({ slides: [slide(0, { transition })] })?.slides[0].transition

  test('is kept when Wis can play it', () => {
    for (const transition of [
      { effect: 'fade', dur: 0 },
      { effect: 'push', toward: [0, -1], dur: 1250 },
      { effect: 'wipe', toward: [1, 0], dur: 20_000 },
    ]) {
      assert.deepEqual(read(transition), transition)
    }
    assert.deepEqual(read({ effect: 'push', toward: [-1, 0], dur: 500, scale: 2 }), { effect: 'push', toward: [-1, 0], dur: 500 })
  })

  test('is dropped when it cannot be played, so the slide just shows', () => {
    for (const bad of [
      { effect: 'vortex', dur: 500 },
      { effect: 'fade', dur: 20_001 },
      { effect: 'fade', dur: -1 },
      { effect: 'fade', dur: 1.5 },
      { effect: 'fade' },
      { effect: 'push', toward: [1, 1], dur: 500 },
      { effect: 'push', toward: [0, 0], dur: 500 },
      { effect: 'wipe', dur: 500 },
      'fade',
    ]) {
      assert.equal(read(bad), undefined, JSON.stringify(bad))
    }
  })
})

describe('a slide’s builds', () => {
  const part = (n, at, from, until) => ({ image: { id: id(n), w: 400, h: 200 }, at, from, ...(until ? { until } : {}) })
  const built = (build) => readDeck({ slides: [slide(0, { build })] })?.slides[0].build

  test('keep the slide without its parts, each part’s place and its clicks', () => {
    const build = { steps: 2, base: { id: id(7), w: 2048, h: 1152 }, layers: [part(8, [0.1, 0.1, 0.5, 0.2], 1), part(9, [0, 0, 1, 1], 0, 2)] }
    assert.deepEqual(built(build), build)
  })

  test('are dropped whole when a part is out of place or time, so the slide shows complete', () => {
    const base = { id: id(7), w: 2048, h: 1152 }
    const good = part(8, [0.1, 0.1, 0.5, 0.2], 1)
    for (const bad of [
      part(9, [0.9, 0, 0.5, 1], 1),
      part(10, [0, 0, 1, 1], 3),
      part(11, [0, 0, 1, 1], 1, 1),
      part(12, [0, 0, 1, 1], 1.5),
      part(13, [0, 0, 1, 1], -1),
      { at: [0, 0, 1, 1], from: 1 },
    ]) {
      assert.equal(built({ steps: 2, base, layers: [good, bad] }), undefined, JSON.stringify(bad))
    }
    assert.equal(built({ steps: 2, base: { id: 'x' }, layers: [good] }), undefined)
    assert.equal(built({ steps: 99, base, layers: [good] }), undefined)
    assert.equal(built({ steps: 2, base, layers: Array.from({ length: 41 }, () => good) }), undefined)
    assert.equal(built({ steps: 2, base, layers: [] }), undefined)
  })

  test('keep how each part comes and goes', () => {
    const base = { id: id(7), w: 2048, h: 1152 }
    const motions = [
      { effect: 'appear', at: 0, dur: 1 },
      { effect: 'fade', at: 500, dur: 500 },
      { effect: 'fly', side: [-1, 1], at: 0, dur: 750 },
      { effect: 'wipe', side: [0, 1], at: 60_000, dur: 20_000 },
      { effect: 'zoom', scale: 0, fade: true, at: 0, dur: 500 },
      { effect: 'zoom', scale: 4, fade: false, at: 0, dur: 500 },
    ]
    for (const motion of motions) {
      const layer = { ...part(8, [0, 0, 1, 1], 1, 2), enter: motion, leave: motion }
      assert.deepEqual(built({ steps: 2, base, layers: [layer] }).layers[0], layer, JSON.stringify(motion))
    }
  })

  test('let a part with a motion they cannot play come and go at once', () => {
    const base = { id: id(7), w: 2048, h: 1152 }
    for (const bad of [
      { effect: 'spin', at: 0, dur: 500 },
      { effect: 'fade', at: -1, dur: 500 },
      { effect: 'fade', at: 0, dur: 20_001 },
      { effect: 'fade', at: 60_001, dur: 500 },
      { effect: 'fade', at: 0.5, dur: 500 },
      { effect: 'fly', side: [0, 0], at: 0, dur: 500 },
      { effect: 'fly', side: [2, 0], at: 0, dur: 500 },
      { effect: 'fly', side: [0.5, 0], at: 0, dur: 500 },
      { effect: 'fly', at: 0, dur: 500 },
      { effect: 'wipe', side: [1, 1], at: 0, dur: 500 },
      { effect: 'zoom', scale: 5, fade: false, at: 0, dur: 500 },
      { effect: 'zoom', scale: 1, at: 0, dur: 500 },
      { effect: 'zoom', scale: -1, fade: false, at: 0, dur: 500 },
      { effect: 'zoom', scale: Number.NaN, fade: false, at: 0, dur: 500 },
      { effect: 'fade', at: Number.POSITIVE_INFINITY, dur: 500 },
      { effect: 'fade', at: 0, dur: Number.NaN },
      'fade',
    ]) {
      const layer = { ...part(8, [0, 0, 1, 1], 1, 2), enter: bad, leave: bad }
      assert.deepEqual(built({ steps: 2, base, layers: [layer] }).layers[0], part(8, [0, 0, 1, 1], 1, 2), JSON.stringify(bad))
    }
    const extra = { effect: 'fly', side: [0, 1], at: 0, dur: 500, scale: 2, html: '<b>' }
    const kept = built({ steps: 2, base, layers: [{ ...part(8, [0, 0, 1, 1], 1), enter: extra }] }).layers[0]
    assert.deepEqual(kept.enter, { effect: 'fly', side: [0, 1], at: 0, dur: 500 })
  })

  test('let a part stay until the end of the slide', () => {
    const base = { id: id(7), w: 2048, h: 1152 }
    assert.equal(built({ steps: 2, base, layers: [part(8, [0, 0, 1, 1], 0, 2)] }).layers[0].until, 2)
  })

  test('name their pictures for copies', () => {
    const build = { steps: 1, base: { id: id(7), w: 2048, h: 1152 }, layers: [part(8, [0.1, 0.1, 0.5, 0.2], 1)] }
    const card = deckCard('d', { x: 0, y: 0 }, 'Deck', { slides: [slide(0, { build }), slide(1)] })
    assert.deepEqual(deckImageIds(card), [id(0), id(7), id(8), id(1)])
  })
})

describe('a new deck card', () => {
  test('is sized so the first slide shows whole above its notes', () => {
    const card = deckCard('d', { x: 100, y: 100 }, 'Deck', deck(3))
    assert.equal(card.kind, 'deck')
    assert.equal(card.text, 'Deck')
    assert.equal(card.h, deckHeight(card.w, card.deck.slides[0].image))
    assert.equal(card.x, 100 - card.w / 2)
    assert.ok(deckHeight(720, { w: 1024, h: 768 }) > deckHeight(720, { w: 2048, h: 1152 }))
  })
})

describe('flipping slides', () => {
  const card = deckCard('d', { x: 0, y: 0 }, 'Deck', deck(3))

  test('shows the slide picked, and nothing changes for the one already shown', () => {
    const doc = docWith(card)
    const flipped = flipDeck(doc, 'd', 2)
    assert.equal(shownSlide(flipped.cards[0].deck), 2)
    assert.equal(flipDeck(flipped, 'd', 2), flipped)
    assert.equal(flipDeck(doc, 'd', 9), doc)
    assert.equal(flipDeck(doc, 'nope', 1), doc)
  })

  test('takes the arrow keys: back on left and up, on for right and down', () => {
    const doc = docWith(card)
    assert.equal(shownSlide(deckStep(doc, 'd', 'right').cards[0].deck), 1)
    assert.equal(shownSlide(deckStep(doc, 'd', 'down').cards[0].deck), 1)
    const last = flipDeck(doc, 'd', 2)
    assert.equal(shownSlide(deckStep(last, 'd', 'left').cards[0].deck), 1)
    assert.equal(shownSlide(deckStep(last, 'd', 'up').cards[0].deck), 1)
    assert.equal(deckStep(doc, 'd', 'up'), null)
    assert.equal(deckStep(last, 'd', 'right'), null)
  })

  test('steps one slide at a time and stops at the ends', () => {
    const doc = docWith(card)
    const next = stepDeck(doc, 'd', 1)
    assert.equal(shownSlide(next.cards[0].deck), 1)
    assert.equal(stepDeck(doc, 'd', -1), null)
    assert.equal(stepDeck(flipDeck(doc, 'd', 2), 'd', 1), null)
    assert.equal(stepDeck(doc, 'nope', 1), null)
    const folded = docWith({ ...card, collapsed: { w: card.w, h: card.h }, w: 56, h: 56 })
    assert.equal(stepDeck(folded, 'd', 1), null)
  })
})

describe('slide notes', () => {
  const doc = docWith(deckCard('d', { x: 0, y: 0 }, 'Deck', deck(2)))

  test('are kept per slide, and cleared when emptied', () => {
    const noted = setSlideNotes(doc, 'd', 1, 'Point **two**')
    assert.equal(noted.cards[0].deck.slides[1].notes, 'Point **two**')
    assert.equal(noted.cards[0].deck.slides[0].notes, undefined)
    assert.equal(setSlideNotes(noted, 'd', 1, 'Point **two**'), noted)
    assert.equal('notes' in setSlideNotes(noted, 'd', 1, '  \n').cards[0].deck.slides[1], false)
    assert.equal(setSlideNotes(doc, 'd', 5, 'x'), doc)
  })

  test('drop trailing blank lines, which alone change nothing', () => {
    const noted = setSlideNotes(doc, 'd', 1, '> Quoted\n\nSaid  \n\n')
    assert.equal(noted.cards[0].deck.slides[1].notes, '> Quoted\n\nSaid')
    assert.equal(setSlideNotes(noted, 'd', 1, '> Quoted\n\nSaid\n\n'), noted)
  })
})

describe('slide highlights', () => {
  const lines = [[0.1, 0.2, 0.5, 0.05, 'Title text']]
  const doc = docWith(deckCard('d', { x: 0, y: 0 }, 'Deck', { slides: [slide(0, { lines }), slide(1, { lines })] }))

  test('are kept per slide, and cleared when the last goes', () => {
    const marked = setSlideMarks(doc, 'd', 1, [[0, 0, 0, 5]])
    assert.deepEqual(marked.cards[0].deck.slides[1].marks, [[0, 0, 0, 5]])
    assert.equal('marks' in marked.cards[0].deck.slides[0], false)
    assert.equal('marks' in setSlideMarks(marked, 'd', 1, []).cards[0].deck.slides[1], false)
  })

  test('the same highlights again change nothing, so make no undo step', () => {
    const marked = setSlideMarks(doc, 'd', 1, [[0, 0, 0, 5]])
    assert.equal(setSlideMarks(marked, 'd', 1, [[0, 0, 0, 5]]), marked)
    assert.equal(setSlideMarks(doc, 'd', 0, []), doc)
    assert.equal(setSlideMarks(doc, 'd', 5, [[0, 0, 0, 5]]), doc)
  })
})

describe('deck pictures', () => {
  test('are named for copies, every slide', () => {
    const card = deckCard('d', { x: 0, y: 0 }, 'Deck', deck(2))
    assert.deepEqual(deckImageIds(card), [id(0), id(1)])
    assert.deepEqual(deckImageIds({ id: 'n', x: 0, y: 0, w: 1, text: '' }), [])
  })

  test('show the full slide only once it is drawn larger than its preview', () => {
    const card = deckCard('d', { x: 0, y: 0 }, 'Deck', deck(1))
    assert.equal(slidesNeedFull(card, 0.25, 2), false)
    assert.equal(slidesNeedFull(card, 1, 2), true)
  })

  test('come from PDF and PowerPoint files', () => {
    const pptx = 'application/vnd.openxmlformats-officedocument.presentationml.presentation'
    assert.equal(isDeckFile({ type: 'application/pdf', name: 'a.pdf' }), true)
    assert.equal(isDeckFile({ type: '', name: 'Slides.PDF' }), true)
    assert.equal(isDeckFile({ type: pptx, name: 'talk' }), true)
    assert.equal(isDeckFile({ type: '', name: 'Talk.PPTX' }), true)
    assert.equal(isDeckFile({ type: 'image/png', name: 'a.png' }), false)
    assert.equal(deckKind({ type: pptx, name: 'talk' }), 'pptx')
    assert.equal(deckKind({ type: '', name: 'Talk.pptx' }), 'pptx')
    assert.equal(deckKind({ type: 'application/pdf', name: 'a.pdf' }), 'pdf')
  })

  test('remember what kind of file they came from, and call its parts pages or slides', () => {
    for (const kind of ['pdf', 'pptx', 'ppt', 'docx', 'doc']) {
      assert.equal(readDeck({ ...deck(1), kind })?.kind, kind)
    }
    assert.equal(readDeck({ ...deck(1), kind: 'exe' })?.kind, undefined)
    assert.equal(deckUnit({ kind: 'pptx' }), 'slide')
    assert.equal(deckUnit({ kind: 'ppt' }), 'slide')
    assert.equal(deckUnit({ kind: 'pdf' }), 'page')
    assert.equal(deckUnit({ kind: 'docx' }), 'page')
    assert.equal(deckUnit({ kind: 'doc' }), 'page')
    assert.equal(deckUnit({}), 'slide', 'a deck from before kinds were kept')
  })

  test('come from old PowerPoint files', () => {
    assert.equal(deckKind({ type: 'application/vnd.ms-powerpoint', name: 'talk' }), 'ppt')
    assert.equal(deckKind({ type: '', name: 'Old talk.PPT' }), 'ppt')
    assert.equal(deckKind({ type: '', name: 'show.pps' }), 'ppt', 'a show is the same format')
    assert.equal(deckKind({ type: 'application/vnd.ms-powerpoint', name: 'design.pot' }), 'ppt')
    assert.equal(isDeckFile({ type: '', name: 'talk.key' }), false)
  })

  test('come from Word files, new and old', () => {
    const docx = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
    assert.equal(deckKind({ type: docx, name: 'notes' }), 'docx')
    assert.equal(deckKind({ type: '', name: 'Notes.DOCX' }), 'docx')
    assert.equal(deckKind({ type: 'application/msword', name: 'notes' }), 'doc')
    assert.equal(deckKind({ type: '', name: 'old notes.doc' }), 'doc')
    assert.equal(isDeckFile({ type: '', name: 'notes.docm' }), false)
    assert.equal(isDeckFile({ type: 'text/plain', name: 'a.txt' }), false)
  })
})

describe('what Rust answers when a file opens', () => {
  test('becomes a deck with the slides it kept', () => {
    const reply = { status: 'opened', slides: [slide(1, { lines: [[0, 0, 1, 0.1, 'Hi']] })], total: 4 }
    assert.deepEqual(deckFromReply(reply), { deck: { slides: [slide(1, { lines: [[0, 0, 1, 0.1, 'Hi']] })], total: 4 } })
  })

  test('says why when the rest of the file stopped short', () => {
    const reply = { status: 'opened', slides: [slide(1)], total: 1, stopped: 'The rest took too long to open.' }
    assert.deepEqual(deckFromReply(reply), { deck: { slides: [slide(1)] }, stopped: 'The rest took too long to open.' })
    assert.equal(deckFromReply({ ...reply, stopped: 42 }).stopped, undefined)
  })

  test('says why when it did not open', () => {
    assert.throws(() => deckFromReply({ status: 'locked' }), /locked/)
    assert.throws(() => deckFromReply({ status: 'unreadable' }), /could not open/)
    assert.throws(() => deckFromReply({ status: 'opened', slides: [] }), /could not open/)
    assert.throws(() => deckFromReply(null), /could not open/)
  })
})
