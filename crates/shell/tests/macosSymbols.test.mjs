// How `scripts/macos-symbols.mjs` records what the oldest supported macOS
// exports, and checks a build's imports against it.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, test } from 'node:test'
import { gunzipSync } from 'node:zlib'

import {
  checkImports,
  decodeList,
  encodeList,
  parseImports,
  parseLoads,
  readTbd,
  shortName,
} from '../scripts/macos-symbols.mjs'

const TBD = `--- !tapi-tbd
tbd-version:     4
targets:         [ x86_64-macos, arm64-macos, arm64e-macos ]
install-name:    '/usr/lib/libSystem.B.dylib'
reexported-libraries:
  - targets:         [ x86_64-macos, arm64-macos,
                       arm64e-macos ]
    libraries:       [ '/usr/lib/system/libdyld.dylib' ]
exports:
  - targets:         [ x86_64-macos, arm64-macos, arm64e-macos ]
    symbols:         [ _open, '_a,b', 'it''s',
                       '$ld$hide$os14.0$_old', '_$s4main3FooVMn' ]
  - targets:         [ x86_64-macos ]
    symbols:         [ _intel_only ]
...
--- !tapi-tbd
tbd-version:     4
targets:         [ arm64-macos ]
install-name:    '/usr/lib/system/libdyld.dylib'
exports:
  - targets:         [ arm64-macos ]
    symbols:         [ _dlsym ]
    objc-classes:    [ WKWebView ]
    objc-eh-types:   [ NSException ]
    objc-ivars:      [ NSView._frame ]
    weak-symbols:    [ _weakly ]
reexports:
  - targets:         [ arm64-macos ]
    symbols:         [ _moved_here ]
...
--- !tapi-tbd
tbd-version:     4
targets:         [ x86_64-macos ]
install-name:    '/usr/lib/libintel.dylib'
...
`

describe('reading a text stub', () => {
  const docs = readTbd(TBD, 'arm64-macos')

  test('takes every library built for the target, with what it re-exports', () => {
    assert.deepEqual(
      docs.map((d) => [d.installName, d.reexports]),
      [
        ['/usr/lib/libSystem.B.dylib', ['/usr/lib/system/libdyld.dylib']],
        ['/usr/lib/system/libdyld.dylib', []],
      ],
    )
  })

  test('keeps quoted names whole and leaves out linker directives, Swift and other targets', () => {
    assert.deepEqual(docs[0].exports, ['_a,b', '_open', "it's"])
  })

  test('spells out Objective-C names and keeps weak and re-exported symbols', () => {
    assert.deepEqual(docs[1].exports, [
      '_OBJC_CLASS_$_WKWebView',
      '_OBJC_EHTYPE_$_NSException',
      '_OBJC_IVAR_$_NSView._frame',
      '_OBJC_METACLASS_$_WKWebView',
      '_dlsym',
      '_moved_here',
      '_weakly',
    ])
  })

  test('refuses a stub format it does not know', () => {
    assert.throws(() => readTbd('--- !tapi-tbd-v3\ntbd-version: 3\n', 'arm64-macos'), /tbd-version 3/)
  })
})

const LIST = {
  version: '14.0',
  target: 'arm64-macos',
  libraries: [
    { installName: '/usr/lib/libSystem.B.dylib', exports: ['_open'], reexports: ['/usr/lib/system/libdyld.dylib'] },
    { installName: '/usr/lib/system/libdyld.dylib', exports: ['_dlsym'], reexports: [] },
    { installName: '/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit', exports: ['_NSApp'], reexports: [] },
  ],
  present: ['/System/Library/Frameworks/Speech.framework/Versions/A/Speech'],
}

test('the recorded list is for the oldest macOS Wis supports', () => {
  const conf = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'))
  const gz = readFileSync(new URL('../scripts/macos-floor-exports.txt.gz', import.meta.url))
  const { version, target, libraries } = decodeList(gunzipSync(gz).toString('utf8'))
  assert.equal(version, conf.bundle.macOS.minimumSystemVersion)
  assert.equal(target, 'arm64-macos')
  assert.ok(libraries.some((lib) => lib.installName === '/usr/lib/libSystem.B.dylib'))
})

test('a list reads back as it was written', () => {
  assert.deepEqual(decodeList(encodeList(LIST)), LIST)
})

test('a library is known by the short name nm prints', () => {
  assert.equal(shortName('/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit'), 'AppKit')
  assert.equal(shortName('/usr/lib/libSystem.B.dylib'), 'libSystem')
  assert.equal(shortName('/usr/lib/libiconv.2.dylib'), 'libiconv')
  assert.equal(shortName('/usr/lib/libc++.1.dylib'), 'libc++')
  assert.equal(shortName('/usr/lib/swift/libswiftCore.dylib'), 'libswiftCore')
  assert.equal(shortName('@rpath/libswift_Concurrency.dylib'), 'libswift_Concurrency')
})

test('the libraries a binary loads, and which load weakly', () => {
  const otool = `wis-browser:
Load command 12
          cmd LC_LOAD_DYLIB
      cmdsize 56
         name /usr/lib/libSystem.B.dylib (offset 24)
   time stamp 2 Thu Jan  1 07:30:02 1970
Load command 13
          cmd LC_LOAD_WEAK_DYLIB
      cmdsize 88
         name /System/Library/Frameworks/Translation.framework/Versions/A/Translation (offset 24)
Load command 14
          cmd LC_RPATH
      cmdsize 32
         path /usr/lib/swift (offset 12)
`
  assert.deepEqual(parseLoads(otool), [
    { path: '/usr/lib/libSystem.B.dylib', weak: false },
    { path: '/System/Library/Frameworks/Translation.framework/Versions/A/Translation', weak: true },
  ])
})

test('the symbols a binary imports, and from where', () => {
  const nm = `wis-browser (for architecture arm64):
                 (undefined) external _open (from libSystem)
                 (undefined) weak external _OBJC_CLASS_$_TranslationSession (from Translation)
                 (undefined) external _lookup (dynamically looked up)
`
  assert.deepEqual(parseImports(nm), [
    { symbol: '_open', from: 'libSystem', weak: false },
    { symbol: '_OBJC_CLASS_$_TranslationSession', from: 'Translation', weak: true },
    { symbol: '_lookup', from: null, weak: false },
  ])
})

describe('checking a build against the list', () => {
  const SYSTEM = { path: '/usr/lib/libSystem.B.dylib', weak: false }
  const strong = (symbol, from = 'libSystem') => ({ symbol, from, weak: false })
  const check = (loads, imports) => checkImports({ loads, imports }, LIST)

  test('passes what the library or one it re-exports holds', () => {
    const result = check([SYSTEM], [strong('_open'), strong('_dlsym')])
    assert.deepEqual(result, { checked: 2, swift: 0, problems: [] })
  })

  test('names a strong symbol the oldest macOS lacks, but lets a weak one through', () => {
    const result = check([SYSTEM], [strong('_newer'), { symbol: '_newer_weak', from: 'libSystem', weak: true }])
    assert.deepEqual(result.problems, ['libSystem: _newer is not on macOS 14.0'])
  })

  test('leaves Swift symbols to the compiler, which checks their availability', () => {
    const result = check([SYSTEM], [strong('_$s10Foundation4DataVMn')])
    assert.deepEqual(result, { checked: 0, swift: 1, problems: [] })
  })

  test('needs a library missing there to load weakly, and then skips its symbols', () => {
    const translation = '/System/Library/Frameworks/Translation.framework/Versions/A/Translation'
    const imports = [strong('_OBJC_CLASS_$_TranslationSession', 'Translation')]
    assert.deepEqual(check([{ path: translation, weak: true }], imports).problems, [])
    assert.deepEqual(check([{ path: translation, weak: false }], imports).problems, [
      `${translation} is not on macOS 14.0, so it must load weakly`,
    ])
  })

  test('still checks a weakly loaded library that is there', () => {
    const appKit = { path: LIST.libraries[2].installName, weak: true }
    assert.deepEqual(check([appKit], [strong('_NSApp', 'AppKit'), strong('_NSNew', 'AppKit')]).problems, [
      'AppKit: _NSNew is not on macOS 14.0',
    ])
  })

  test('skips libraries the app bundles', () => {
    const concurrency = { path: '@rpath/libswift_Concurrency.dylib', weak: false }
    const result = check([concurrency], [strong('_swift_task_create', 'libswift_Concurrency')])
    assert.deepEqual(result, { checked: 0, swift: 0, problems: [] })
  })

  test('asks for a new recording when a library there was never recorded', () => {
    const speech = { path: LIST.present[0], weak: false }
    assert.deepEqual(check([speech], [strong('_SFSpeech', 'Speech')]).problems, [
      'Speech: not in the recorded list; record it again from the macOS 14.0 SDK',
    ])
  })

  test('names an import whose library it cannot tell', () => {
    const imports = [strong('_x', 'Nowhere'), { symbol: '_lookup', from: null, weak: false }]
    assert.deepEqual(check([SYSTEM], imports).problems, [
      '_x: from Nowhere, which the binary does not load',
      '_lookup: bound by flat lookup, which this check cannot follow',
    ])
  })
})
