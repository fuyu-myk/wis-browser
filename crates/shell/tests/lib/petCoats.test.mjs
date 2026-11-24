// The launchpad animal's coats (`features/launchpad-pet/lib/coats.ts`).

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'

import { ANIMALS, COATS, coatById, coatsOf, colourOf } from '../../src/features/launchpad-pet/lib/coats.ts'

const RUST = readFileSync(new URL('../../../core/src/tabs/launchpad_pet.rs', import.meta.url), 'utf8')
const LIST_AT = RUST.indexOf('pub const PET_COATS')
const RUST_COATS = [...RUST.slice(LIST_AT, RUST.indexOf('];', LIST_AT)).matchAll(/"([^"]+)"/g)].map((m) => m[1])
const ROLES = [...'abcefhkmnprstw']

describe('coats', () => {
  test('the coats mirror PET_COATS in the Rust core, in order', () => {
    assert.ok(RUST_COATS.length > 20)
    assert.deepEqual(COATS.map((c) => c.id), RUST_COATS)
  })

  test('every animal has coats and every coat belongs to its animal', () => {
    for (const animal of ANIMALS) {
      const coats = coatsOf(animal)
      assert.ok(coats.length >= 3, animal)
      for (const coat of coats) assert.ok(coat.id.startsWith(`${animal}/`), coat.id)
    }
    assert.equal(ANIMALS.reduce((n, a) => n + coatsOf(a).length, 0), COATS.length)
  })

  test('a coat is found by its id and nothing else is', () => {
    assert.equal(coatById('duck/mallard')?.name, 'Mallard')
    for (const id of ['', 'duck', 'duck/', 'duck/swan', 'DUCK/MALLARD']) assert.equal(coatById(id), null, id)
  })

  test('every part of every coat resolves to a colour', () => {
    for (const coat of COATS) for (const role of ROLES) assert.match(colourOf(coat, role), /^#[0-9a-f]{6}$/, `${coat.id} ${role}`)
  })

  test('parts a coat leaves out take the nearest colour it has', () => {
    const tabby = coatById('cat/grey-tabby'), tuxedo = coatById('cat/tuxedo'), white = coatById('duck/white')
    assert.equal(colourOf(tabby, 'f'), colourOf(tabby, 'a'))
    assert.equal(colourOf(tuxedo, 'f'), '#f2f2f2')
    assert.equal(colourOf(tabby, 'm'), colourOf(tabby, 'b'))
    assert.equal(colourOf(white, 'r'), colourOf(white, 'a'))
    assert.equal(colourOf(coatById('duck/mallard'), 'h'), '#2e8a57')
  })
})
