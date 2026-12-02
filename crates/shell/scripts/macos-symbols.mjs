// Checks that a macOS build binds no symbol the oldest supported macOS lacks.
// That macOS fails to launch an app with one (v0.4.0 on macOS 14), and Rust
// `extern` items always bind strongly. Swift symbols are left to swiftc, which
// checks their availability against the same deployment target.
//
//   node scripts/macos-symbols.mjs check <binary> [list]
//   node scripts/macos-symbols.mjs record <sdk> <binary> [list]
//
// `record` reads the text stubs of that macOS's SDK (Command Line Tools for the
// Xcode that shipped it) and keeps the exports of every library the binary
// loads, with those they re-export. Run it again when Wis loads a new library.

import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gunzipSync, gzipSync } from 'node:zlib'

const ARCH = 'arm64'
const TARGET = 'arm64-macos'
const DEFAULT_LIST = fileURLToPath(new URL('macos-floor-exports.txt.gz', import.meta.url))

const SWIFT = /^_(\$[sSe]|OBJC_(META)?CLASS_\$__Tt|swift_|_swift_)/
const OBJC = {
  'objc-classes': ['_OBJC_CLASS_$_', '_OBJC_METACLASS_$_'],
  'objc-eh-types': ['_OBJC_EHTYPE_$_'],
  'objc-ivars': ['_OBJC_IVAR_$_'],
}
const PLAIN = ['symbols', 'weak-symbols', 'thread-local-symbols']

export const isSwift = (symbol) => SWIFT.test(symbol)

// A YAML flow sequence from `[`, which may run over several lines.
function readFlow(src, start) {
  const items = []
  let pos = start + 1
  for (;;) {
    while (/[\s,]/.test(src[pos] ?? '')) pos++
    const c = src[pos]
    if (c === undefined) throw new Error('unclosed [ in text stub')
    if (c === ']') return [items, pos + 1]
    if (c === "'") {
      let value = ''
      for (pos++; ; pos++) {
        if (src[pos] === undefined) throw new Error("unclosed ' in text stub")
        if (src[pos] === "'" && src[pos + 1] === "'") value += src[pos++]
        else if (src[pos] === "'") break
        else value += src[pos]
      }
      items.push(value)
      pos++
    } else {
      const end = src.slice(pos).search(/[,\]\n]/)
      if (end < 0) throw new Error('unclosed [ in text stub')
      items.push(src.slice(pos, pos + end).trim())
      pos += end
    }
  }
}

const unquote = (value) => (/^'.*'$/.test(value) ? value.slice(1, -1).replaceAll("''", "'") : value)

// One `--- !tapi-tbd` document: top-level scalars, flow sequences, and lists of mappings.
function parseDoc(src) {
  const doc = {}
  const key = /( *)(- +)?([A-Za-z0-9-]+):[ \t]*/y
  let section = null
  let item = null
  let pos = src.indexOf('\n') + 1
  while (pos > 0 && pos < src.length) {
    const lineEnd = src.indexOf('\n', pos) < 0 ? src.length : src.indexOf('\n', pos)
    key.lastIndex = pos
    const m = key.exec(src)
    if (!m) {
      pos = lineEnd + 1
      continue
    }
    const [, indent, dash, name] = m
    let value
    if (src[key.lastIndex] === '[') {
      ;[value, pos] = readFlow(src, key.lastIndex)
      pos = src.indexOf('\n', pos) + 1 || src.length
    } else {
      value = unquote(src.slice(key.lastIndex, lineEnd).trim())
      pos = lineEnd + 1
    }
    if (!indent && !dash) {
      section = value === '' ? [] : null
      doc[name] = section ?? value
    } else if (section) {
      if (dash) section.push((item = {}))
      if (item) item[name] = value
    }
  }
  return doc
}

const forTarget = (items, target) => (items ?? []).filter((i) => i.targets?.includes(target))

/** The libraries in a `.tbd` text stub built for `target`, with their exports and re-exports. */
export function readTbd(text, target) {
  return text
    .split(/^--- /m)
    .slice(1)
    .map(parseDoc)
    .filter((doc) => {
      if (doc['tbd-version'] !== '4') throw new Error(`tbd-version ${doc['tbd-version']} is not supported`)
      return doc.targets?.includes(target)
    })
    .map((doc) => {
      const exports = new Set()
      for (const item of forTarget([...(doc.exports ?? []), ...(doc.reexports ?? [])], target)) {
        for (const kind of PLAIN) for (const s of item[kind] ?? []) exports.add(s)
        for (const [kind, prefixes] of Object.entries(OBJC)) {
          for (const name of item[kind] ?? []) for (const p of prefixes) exports.add(p + name)
        }
      }
      const kept = [...exports].filter((s) => !s.startsWith('$ld$') && !isSwift(s)).sort()
      const reexports = forTarget(doc['reexported-libraries'], target).flatMap((i) => i.libraries ?? [])
      return { installName: doc['install-name'], exports: kept, reexports }
    })
}

export function encodeList({ version, target, libraries, present }) {
  const lines = [`@version ${version}`, `@target ${target}`]
  for (const lib of libraries) {
    lines.push(`@library ${lib.installName}`, ...lib.reexports.map((r) => `@reexport ${r}`), ...lib.exports)
  }
  lines.push(...present.map((p) => `@present ${p}`))
  return `${lines.join('\n')}\n`
}

export function decodeList(text) {
  const list = { version: null, target: null, libraries: [], present: [] }
  let lib = null
  for (const line of text.split('\n')) {
    if (!line) continue
    const [, directive, value] = /^@(\w+) (.*)$/.exec(line) ?? []
    if (directive === 'library') list.libraries.push((lib = { installName: value, exports: [], reexports: [] }))
    else if (directive === 'reexport') lib.reexports.push(value)
    else if (directive === 'present') list.present.push(value)
    else if (directive === 'version' || directive === 'target') list[directive] = value
    else lib.exports.push(line)
  }
  return list
}

/** The name `nm -m` gives a library: the framework, or the dylib without version suffixes. */
export function shortName(path) {
  const name = path.split('/').pop().replace(/\.dylib$/, '')
  return name.startsWith('lib') ? name.replace(/\.[A-Z0-9]+$/, '') : name
}

/** Every library `otool -l` lists as loaded, and whether it loads weakly. */
export function parseLoads(otool) {
  const loads = []
  let cmd = null
  for (const line of otool.split('\n')) {
    const field = /^\s*(cmd|name) (.*?)(?: \(offset \d+\))?$/.exec(line)
    if (field?.[1] === 'cmd') cmd = field[2]
    else if (field && /^LC_(LOAD|LOAD_WEAK|REEXPORT|LAZY_LOAD|LOAD_UPWARD)_DYLIB$/.test(cmd)) {
      loads.push({ path: field[2], weak: cmd === 'LC_LOAD_WEAK_DYLIB' })
    }
  }
  return loads
}

/** Every undefined symbol `nm -m -u` lists; `from` is null for a flat-namespace lookup. */
export function parseImports(nm) {
  const imports = []
  for (const line of nm.split('\n')) {
    const m = /^\s*\(undefined\) (weak )?external (\S+) \((?:from (\S+)|dynamically looked up)\)\s*$/.exec(line)
    if (m) imports.push({ symbol: m[2], from: m[3] ?? null, weak: Boolean(m[1]) })
    else if (line.includes('(undefined)')) throw new Error(`unreadable nm line: ${line.trim()}`)
  }
  return imports
}

/** The problems a binary's `loads` and `imports` would meet on the macOS the list records. */
export function checkImports({ loads, imports }, list) {
  const recorded = new Map(list.libraries.map((lib) => [lib.installName, lib]))
  const present = new Set(list.present)
  const onFloor = (path) => recorded.has(path) || present.has(path)
  const memo = new Map()
  const exportsOf = (path) => {
    if (!memo.has(path)) {
      memo.set(path, new Set())
      const lib = recorded.get(path)
      const all = new Set(lib.exports)
      for (const r of lib.reexports) if (recorded.has(r)) for (const s of exportsOf(r)) all.add(s)
      memo.set(path, all)
    }
    return memo.get(path)
  }

  const problems = []
  const byName = new Map(loads.map((load) => [shortName(load.path), load]))
  for (const load of loads) {
    if (!load.path.startsWith('@') && !load.weak && !onFloor(load.path)) {
      problems.push(`${load.path} is not on macOS ${list.version}, so it must load weakly`)
    }
  }
  let checked = 0
  let swift = 0
  for (const { symbol, from, weak } of imports) {
    if (weak || symbol === 'dyld_stub_binder') continue
    if (from === null) {
      problems.push(`${symbol}: bound by flat lookup, which this check cannot follow`)
      continue
    }
    const load = byName.get(from)
    if (!load) {
      problems.push(`${symbol}: from ${from}, which the binary does not load`)
      continue
    }
    if (load.path.startsWith('@') || !onFloor(load.path)) continue
    if (isSwift(symbol)) {
      swift++
      continue
    }
    if (!recorded.has(load.path)) {
      const note = `${from}: not in the recorded list; record it again from the macOS ${list.version} SDK`
      if (!problems.includes(note)) problems.push(note)
      continue
    }
    checked++
    if (!exportsOf(load.path).has(symbol)) problems.push(`${from}: ${symbol} is not on macOS ${list.version}`)
  }
  return { checked, swift, problems }
}

const run = (cmd, args) => execFileSync(cmd, args, { encoding: 'utf8', maxBuffer: 1 << 28 })

function record(sdk, binary, out) {
  const { Version: version } = JSON.parse(readFileSync(join(sdk, 'SDKSettings.json'), 'utf8'))
  const docs = new Map()
  for (const file of readdirSync(sdk, { recursive: true })) {
    if (!String(file).endsWith('.tbd')) continue
    for (const doc of readTbd(readFileSync(join(sdk, String(file)), 'utf8'), TARGET)) docs.set(doc.installName, doc)
  }
  const libraries = []
  const visit = (path) => {
    const doc = docs.get(path)
    if (!doc || libraries.includes(doc)) return
    libraries.push(doc)
    doc.reexports.forEach(visit)
  }
  parseLoads(run('otool', ['-arch', ARCH, '-l', binary])).forEach((load) => visit(load.path))
  const present = [...docs.keys()].filter((path) => !libraries.includes(docs.get(path))).sort()
  writeFileSync(out, gzipSync(encodeList({ version, target: TARGET, libraries, present }), { level: 9 }))
  const symbols = libraries.reduce((n, lib) => n + lib.exports.length, 0)
  console.log(`Recorded ${symbols} symbols from ${libraries.length} libraries of the macOS ${version} SDK`)
}

function check(binary, listPath) {
  const list = decodeList(gunzipSync(readFileSync(listPath)).toString('utf8'))
  const loads = parseLoads(run('otool', ['-arch', ARCH, '-l', binary]))
  const imports = parseImports(run('nm', ['-arch', ARCH, '-m', '-u', binary]))
  const { checked, swift, problems } = checkImports({ loads, imports }, list)
  console.log(`Checked ${checked} symbols against macOS ${list.version}; ${swift} Swift symbols left to swiftc`)
  for (const problem of problems) console.log(`MISSING ${problem}`)
  return problems.length === 0
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [command, ...args] = process.argv.slice(2)
  try {
    if (command === 'check' && args.length >= 1) process.exitCode = check(args[0], args[1] ?? DEFAULT_LIST) ? 0 : 1
    else if (command === 'record' && args.length >= 2) record(args[0], args[1], args[2] ?? DEFAULT_LIST)
    else {
      console.error('usage: macos-symbols.mjs check <binary> [list] | record <sdk> <binary> [list]')
      process.exitCode = 2
    }
  } catch (err) {
    console.error(err.message)
    process.exitCode = 2
  }
}
