// The passphrase a new backup needs (`features/settings/lib/backupPassphrase.ts`).

import assert from 'node:assert/strict'
import { test } from 'node:test'

import { MIN_PASSPHRASE_CHARS, passphraseTooShort } from '../../src/features/settings/lib/backupPassphrase.ts'

test('a new backup needs twelve characters besides outer spaces, counted as Rust counts them', () => {
  assert.equal(MIN_PASSPHRASE_CHARS, 12)
  assert.equal(passphraseTooShort('correct horse'), false)
  assert.equal(passphraseTooShort('ééééééééééé🔑'), false)
  assert.equal(passphraseTooShort('\uFEFFelevenchars'), false, 'Rust keeps a byte order mark')
  for (const short of ['', '   ', 'elevenchars', '  elevenchars  ', '🔑🔑🔑🔑🔑🔑', '\u0085elevenchars']) {
    assert.equal(passphraseTooShort(short), true, short)
  }
})
