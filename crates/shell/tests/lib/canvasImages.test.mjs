// Image cards: reading them back, their sizes, where they land, and when a
// card needs the full image (`features/canvas/lib/canvasImages.ts`).

import assert from 'node:assert/strict'
import { describe, test } from 'node:test'

import * as canvas from '../../src/features/canvas/lib/canvas.ts'
import * as images from '../../src/features/canvas/lib/canvasImages.ts'

const ID = '0123456789abcdef0123456789abcdef'
const docOf = (...cards) => ({ version: 1, view: { x: 0, y: 0, k: 1 }, cards, edges: [], frames: [] })
const pictured = (id, w, h, image = { id: ID, w: 2000, h: 1000 }) => ({
  id,
  x: 0,
  y: 0,
  w,
  h,
  kind: 'image',
  image,
  text: 'Chart',
})

describe('stored image cards', () => {
  const read = (raw) => canvas.parseDoc(JSON.stringify({ version: 1, cards: [raw] })).cards

  test('an image card comes back with its image and size', () => {
    assert.deepEqual(read(pictured('a', 400, 200)), [pictured('a', 400, 200)])
  })

  test('an animated image says so, and nothing else counts', () => {
    const moving = pictured('a', 400, 200, { id: ID, w: 2000, h: 1000, animated: true })
    assert.deepEqual(read(moving), [moving])
    assert.deepEqual(read(pictured('a', 400, 200, { id: ID, w: 2000, h: 1000, animated: 'yes' })), [pictured('a', 400, 200)])
  })

  test('a missing height follows the image proportions', () => {
    const { h, ...noHeight } = pictured('a', 400, 200)
    assert.equal(read(noHeight)[0].h, 200)
  })

  test('an image card without a readable image is dropped', () => {
    for (const image of [undefined, null, { id: 'x', w: 1, h: 1 }, { id: ID, w: 0, h: 5 }, { id: ID, w: 5 }]) {
      assert.deepEqual(read({ ...pictured('a', 400, 200), image }), [], JSON.stringify(image))
    }
  })

  test('an image name is kept short, and images never fit, shape or carry stray images', () => {
    const [card] = read({ ...pictured('a', 400, 200), text: 'n'.repeat(500), fit: true, shape: 'diamond' })
    assert.equal(card.text.length, canvas.MAX_IMAGE_NAME)
    assert.equal(card.fit, undefined)
    assert.equal(card.shape, undefined)
    const [note] = read({ id: 'n', x: 0, y: 0, text: 'hi', image: { id: ID, w: 1, h: 1 } })
    assert.equal(note.image, undefined)
  })

  test('image cards take heights of their own, and no shapes or fitting', () => {
    const image = pictured('a', 400, 200)
    assert.equal(canvas.hasHeight(image), true)
    const doc = docOf(image)
    assert.equal(canvas.setCardsShape(doc, ['a'], 'diamond'), doc)
    assert.equal(canvas.setCardsFit(doc, ['a'], true), doc)
    assert.equal(canvas.setFitAll(doc, true).cards[0].fit, undefined)
  })
})

describe('image sizes', () => {
  test('an image larger than the limit scales down to it, keeping its shape', () => {
    assert.deepEqual(images.scaled(5120, 2880, 2560), { w: 2560, h: 1440 })
    assert.deepEqual(images.scaled(1000, 3000, 1024), { w: 341, h: 1024 })
    assert.deepEqual(images.scaled(800, 600, 2560), { w: 800, h: 600 })
  })

  test('a new card shows the image within a box, never narrower than a card', () => {
    assert.deepEqual(images.cardSize({ w: 2000, h: 1000 }), { w: images.IMAGE_BOX, h: images.IMAGE_BOX / 2 })
    assert.deepEqual(images.cardSize({ w: 300, h: 200 }), { w: 300, h: 200 })
    assert.deepEqual(images.cardSize({ w: 1000, h: 4000 }), { w: canvas.MIN_CARD_WIDTH, h: 480 })
    assert.deepEqual(images.cardSize({ w: 16, h: 16 }), { w: canvas.MIN_CARD_WIDTH, h: canvas.MIN_CARD_WIDTH })
    assert.deepEqual(images.cardSize({ w: 2400, h: 100 }), { w: 960, h: canvas.MIN_SHAPE_HEIGHT })
  })

  test('a file name becomes a short title', () => {
    assert.equal(images.imageName('Screen Shot 2026-11-06 at 10.00.png'), 'Screen Shot 2026-11-06 at 10.00')
    assert.equal(images.imageName('  holiday.photo.JPEG '), 'holiday.photo')
    assert.equal(images.imageName('.png'), 'Image')
    assert.equal(images.imageName(''), 'Image')
    assert.equal(images.imageName('x'.repeat(300)).length, canvas.MAX_IMAGE_NAME)
  })

  test('only raster image files are taken', () => {
    assert.equal(images.isImageFile({ type: 'image/png' }), true)
    assert.equal(images.isImageFile({ type: 'image/heic' }), true)
    assert.equal(images.isImageFile({ type: 'image/svg+xml' }), false)
    assert.equal(images.isImageFile({ type: 'text/plain' }), false)
  })
})

describe('placing images', () => {
  test('new image cards sit side by side, centred on the point', () => {
    let n = 0
    const cards = images.imageCards(
      [
        { image: { id: ID, w: 960, h: 480 }, name: 'Wide' },
        { image: { id: ID, w: 200, h: 400 }, name: 'Tall' },
      ],
      { x: 1000, y: 500 },
      () => `img${++n}`,
    )
    const wide = cards[0]
    const tall = cards[1]
    assert.deepEqual(
      cards.map((c) => [c.id, c.kind, c.text, c.w, c.h]),
      [
        ['img1', 'image', 'Wide', 480, 240],
        ['img2', 'image', 'Tall', 200, 400],
      ],
    )
    const left = wide.x
    const right = tall.x + tall.w
    assert.equal(tall.x - (wide.x + wide.w), images.IMAGE_GAP)
    assert.equal((left + right) / 2, 1000)
    assert.equal(wide.y + wide.h / 2, 500)
    assert.equal(tall.y + tall.h / 2, 500)
  })

  test('added image cards never take fitting, even when the canvas fits all', () => {
    const doc = { ...docOf(), fitAll: true }
    const added = images.addCards(doc, [pictured('a', 400, 200)])
    assert.deepEqual(added.cards, [pictured('a', 400, 200)])
  })
})

describe('the image a card shows', () => {
  test('the preview serves until the card shows more pixels than it has', () => {
    const card = pictured('a', 480, 240)
    assert.equal(images.needsFull(card, 1, 2), false)
    assert.equal(images.needsFull(card, 1.2, 2), true)
    assert.equal(images.needsFull(card, 4, 1), true)
  })

  test('an image placed before its preview was stored shows whole until it is', () => {
    const card = pictured('a', 480, 240)
    images.previewDue.add(card.image.id)
    assert.equal(images.needsFull(card, 1, 2), true)
    images.previewDue.delete(card.image.id)
    assert.equal(images.needsFull(card, 1, 2), false)
  })

  test('an animated image always shows whole; its preview is the still for its collapsed square', () => {
    const card = pictured('a', 200, 100, { id: ID, w: 2000, h: 1000, animated: true })
    assert.equal(images.needsFull(card, 0.5, 1), true)
  })

  test('a small image has no preview, so it always shows whole', () => {
    assert.equal(images.needsFull(pictured('a', 480, 240, { id: ID, w: 900, h: 450 }), 4, 2), false)
  })

  test('notes never ask for images', () => {
    assert.equal(images.needsFull({ id: 'n', x: 0, y: 0, w: 900, text: 'hi' }, 4, 2), false)
  })

  test('the address names the image or its preview', () => {
    const large = { id: ID, w: 2000, h: 1000 }
    assert.equal(images.imageSrc(large, true), `/image/${ID}`)
    assert.equal(images.imageSrc(large, false), `/image/${ID}/small`)
  })

  test('an image no larger than a preview has none, so its address is always the image', () => {
    assert.equal(images.imageSrc({ id: ID, w: 1024, h: 600 }, false), `/image/${ID}`)
  })
})

describe('image proportions', () => {
  test('a width sets the height and a height sets the width', () => {
    const card = pictured('a', 400, 200)
    assert.deepEqual(images.keepRatio(card, 'w', 600), { w: 600, h: 300 })
    assert.deepEqual(images.keepRatio(card, 'h', 100), { w: 200, h: 100 })
  })

  test('a captioned card keeps its picture\'s proportions above its caption', () => {
    const card = { ...pictured('a', 400, 200 + canvas.CAPTION_HEIGHT), caption: true }
    assert.deepEqual(images.keepRatio(card, 'w', 600), { w: 600, h: 300 + canvas.CAPTION_HEIGHT })
    assert.deepEqual(images.keepRatio(card, 'h', 100 + canvas.CAPTION_HEIGHT), { w: 200, h: 100 + canvas.CAPTION_HEIGHT })
    assert.deepEqual(images.cardSize({ w: 2000, h: 1000 }, true), { w: images.IMAGE_BOX, h: images.IMAGE_BOX / 2 + canvas.CAPTION_HEIGHT })
    const fitted = images.fitImages(canvas.parseDoc(JSON.stringify(docOf({ ...card, h: 999 }))), ['a'])
    assert.equal(fitted.cards[0].h, 200 + canvas.CAPTION_HEIGHT)
  })

  test('a captioned card keeps its caption line at the card limits', () => {
    const card = { ...pictured('a', 400, 200 + canvas.CAPTION_HEIGHT), caption: true }
    const least = { w: canvas.MIN_CARD_WIDTH, h: canvas.MIN_CARD_WIDTH / 2 + canvas.CAPTION_HEIGHT }
    assert.deepEqual(images.keepRatio(card, 'w', 10), least)
    assert.deepEqual(images.keepRatio(card, 'h', 10), least, 'a height below the caption')
    const most = images.keepRatio(card, 'w', 99_999)
    assert.equal(most.w, canvas.MAX_CARD_WIDTH)
    assert.ok(most.h <= canvas.MAX_CARD_HEIGHT)
    assert.equal(most.h - canvas.CAPTION_HEIGHT, most.w / 2)
  })

  test('proportions hold at the card limits', () => {
    const card = pictured('a', 400, 200)
    assert.deepEqual(images.keepRatio(card, 'h', 10), { w: canvas.MIN_CARD_WIDTH, h: 60 })
    assert.deepEqual(images.keepRatio(card, 'w', 99_999), { w: canvas.MAX_CARD_WIDTH, h: 600 })
    const strip = pictured('s', 960, 40, { id: ID, w: 2400, h: 100 })
    assert.deepEqual(images.keepRatio(strip, 'w', 200), { w: 960, h: canvas.MIN_SHAPE_HEIGHT })
  })

  test('an image too thin for any card size keeps what it can', () => {
    const needle = pictured('n', 120, 4000, { id: ID, w: 10, h: 1000 })
    assert.deepEqual(images.keepRatio(needle, 'w', 120), { w: canvas.MIN_CARD_WIDTH, h: canvas.MAX_CARD_HEIGHT })
  })

  test('a dragged width keeps the proportion inside the limits', () => {
    const limits = { minW: 120, maxW: 1200, minH: 40, maxH: 4000 }
    assert.deepEqual(images.withRatio(500, 2, limits), { w: 500, h: 250 })
    assert.deepEqual(images.withRatio(100, 24, limits), { w: 960, h: 40 })
    assert.deepEqual(images.withRatio(5000, 0.5, limits), { w: 1200, h: 2400 })
  })

  test('fitting gives image cards back their image proportions at their width', () => {
    const doc = docOf(pictured('a', 300, 300), pictured('b', 400, 200), { id: 'n', x: 0, y: 0, w: 300, text: 'hi' })
    const fitted = images.fitImages(doc, ['a', 'b', 'n'])
    assert.deepEqual(
      fitted.cards.map((c) => [c.w, c.h]),
      [
        [300, 150],
        [400, 200],
        [300, undefined],
      ],
    )
    assert.equal(images.fitImages(fitted, ['a', 'b', 'n']), fitted)
  })

  test('a collapsed image keeps its square until restored', () => {
    const doc = canvas.setCardsCollapsed(docOf(pictured('a', 300, 300)), ['a'], true)
    assert.equal(images.fitImages(doc, ['a']), doc)
  })
})

describe('telling a screen reader', () => {
  test('adds are spoken by count', () => {
    assert.equal(images.addedText(1), 'Added an image.')
    assert.equal(images.addedText(3), 'Added 3 images.')
  })
})

describe('deck cards', () => {
  const slide = (w, h) => ({ image: { id: 'c'.repeat(32), w, h } })
  const deck = { id: 'd', x: 0, y: 0, w: 720, h: 300, text: 'Deck', kind: 'deck', deck: { slides: [slide(2048, 1152), slide(1536, 2048)] } }

  test('draw the shown slide sharp once it outgrows its preview', () => {
    assert.equal(images.needsFull(deck, 0.25, 2), false)
    assert.equal(images.needsFull(deck, 1, 2), true)
  })

  test('fit back to the shown slide', () => {
    const doc = { ...canvas.emptyDoc(), cards: [deck] }
    const fitted = images.fitImages(doc, ['d'])
    const first = fitted.cards[0].h
    assert.ok(first > deck.h)
    const turned = images.fitImages({ ...doc, cards: [{ ...deck, deck: { ...deck.deck, at: 1 } }] }, ['d'])
    assert.ok(turned.cards[0].h > first)
    assert.equal(images.fitImages(fitted, ['d']), fitted)
  })
})
