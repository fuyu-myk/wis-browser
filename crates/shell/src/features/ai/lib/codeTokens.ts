/**
 * Colour roles for fenced code blocks: Prism tokenises, and each token type
 * maps to a role the stylesheet paints in Catppuccin (`styles/code.css`).
 */

import '@/features/ai/lib/prismManual'
import Prism, { type Token, type TokenStream } from 'prismjs/components/prism-core.js'
import 'prismjs/components/prism-clike.js'
import 'prismjs/components/prism-markup.js'
import 'prismjs/components/prism-css.js'
import 'prismjs/components/prism-javascript.js'
import 'prismjs/components/prism-c.js'
import 'prismjs/components/prism-cpp.js'
import 'prismjs/components/prism-java.js'
import 'prismjs/components/prism-kotlin.js'
import 'prismjs/components/prism-swift.js'
import 'prismjs/components/prism-csharp.js'
import 'prismjs/components/prism-typescript.js'
import 'prismjs/components/prism-jsx.js'
import 'prismjs/components/prism-tsx.js'
import 'prismjs/components/prism-bash.js'
import 'prismjs/components/prism-python.js'
import 'prismjs/components/prism-rust.js'
import 'prismjs/components/prism-json.js'
import 'prismjs/components/prism-go.js'
import 'prismjs/components/prism-sql.js'
import 'prismjs/components/prism-yaml.js'
import 'prismjs/components/prism-toml.js'
import 'prismjs/components/prism-diff.js'
import 'prismjs/components/prism-docker.js'
import 'prismjs/components/prism-makefile.js'
import 'prismjs/components/prism-ruby.js'

export type CodeRole =
  | 'comment'
  | 'keyword'
  | 'string'
  | 'number'
  | 'function'
  | 'type'
  | 'attr'
  | 'builtin'
  | 'operator'
  | 'punctuation'
  | 'property'
  | 'escape'
  | 'deleted'

export interface CodeRun {
  text: string
  role: CodeRole | null
}

export const MAX_COLOURED_CHARS = 20_000
export const MAX_LINE_CHARS = 1_000
export const SLOW_MS = 16
export const SLOW_MS_PER_CHAR = 0.002
export const MIN_SLOW_CHARS = 2_000

const slowFrom = new Map<string, number>()
const warm = new Set<string>()
const struck = new Set<string>()

const GRAMMARS = new Map<string, string>(
  Object.entries({
    bash: ['bash', 'sh', 'shell', 'zsh', 'shellscript', 'console'],
    python: ['python', 'py', 'python3'],
    rust: ['rust', 'rs'],
    javascript: ['javascript', 'js', 'mjs', 'cjs', 'node'],
    typescript: ['typescript', 'ts', 'mts', 'cts'],
    jsx: ['jsx'],
    tsx: ['tsx'],
    json: ['json', 'jsonc', 'json5'],
    css: ['css'],
    markup: ['html', 'xml', 'svg', 'markup', 'xhtml', 'plist'],
    c: ['c', 'h'],
    cpp: ['cpp', 'c++', 'cc', 'cxx', 'hpp'],
    java: ['java'],
    kotlin: ['kotlin', 'kt', 'kts'],
    swift: ['swift'],
    csharp: ['csharp', 'cs', 'c#'],
    go: ['go', 'golang'],
    sql: ['sql', 'sqlite', 'postgres', 'postgresql', 'psql', 'mysql'],
    yaml: ['yaml', 'yml'],
    toml: ['toml'],
    diff: ['diff', 'patch'],
    docker: ['docker', 'dockerfile'],
    makefile: ['makefile', 'make', 'mk'],
    ruby: ['ruby', 'rb'],
  }).flatMap(([grammar, names]) => names.map((name): [string, string] => [name, grammar])),
)

const ROLES = new Map<string, CodeRole | null>(
  Object.entries({
    comment: ['comment', 'prolog', 'cdata'],
    keyword: ['keyword', 'rule', 'important', 'directive', 'doctype'],
    string: ['string', 'char', 'attr-value', 'template-string', 'string-interpolation', 'regex', 'url', 'inserted'],
    number: ['number', 'boolean', 'constant', 'decorator', 'annotation'],
    function: ['function', 'function-variable', 'macro', 'lifetime-annotation'],
    type: ['class-name', 'namespace', 'attribute'],
    attr: ['attr-name', 'selector'],
    builtin: ['builtin', 'null'],
    operator: ['operator', 'file-descriptor'],
    punctuation: ['punctuation'],
    property: ['property', 'key', 'tag'],
    escape: ['entity', 'shebang', 'escape'],
    deleted: ['deleted'],
    plain: ['interpolation', 'variable', 'parameter', 'environment', 'assign-left', 'literal-property', 'atrule'],
  }).flatMap(([role, types]) =>
    types.map((type): [string, CodeRole | null] => [type, role === 'plain' ? null : (role as CodeRole)]),
  ),
)

/** Where a language's Catppuccin colour for a type differs from the default. */
const OVERRIDES = new Map<string, ReadonlyMap<string, CodeRole>>([
  ['python', new Map([['builtin', 'number']])],
  ['typescript', new Map([['builtin', 'keyword']])],
  ['tsx', new Map([['builtin', 'keyword']])],
])

/** The Prism grammar a fence's language names, if Wis ships one. */
export function grammarFor(lang: string): string | null {
  return GRAMMARS.get(lang.toLowerCase()) ?? null
}

function roleOf(token: Token, overrides: ReadonlyMap<string, CodeRole> | undefined): CodeRole | null | undefined {
  const aliases = token.alias === undefined ? [] : Array.isArray(token.alias) ? token.alias : [token.alias]
  for (const type of [token.type, ...aliases]) {
    const own = overrides?.get(type)
    if (own !== undefined) return own
    if (ROLES.has(type)) return ROLES.get(type)
  }
  return undefined
}

function flatten(
  stream: TokenStream,
  inherited: CodeRole | null,
  overrides: ReadonlyMap<string, CodeRole> | undefined,
  out: CodeRun[],
): void {
  if (typeof stream === 'string') {
    const last = out[out.length - 1]
    if (last && last.role === inherited) out[out.length - 1] = { text: last.text + stream, role: inherited }
    else if (stream !== '') out.push({ text: stream, role: inherited })
    return
  }
  if (Array.isArray(stream)) {
    for (const part of stream) flatten(part, inherited, overrides, out)
    return
  }
  const own = roleOf(stream, overrides)
  flatten(stream.content, own === undefined ? inherited : own, overrides, out)
}

function hasLongLine(text: string): boolean {
  let start = 0
  for (;;) {
    const end = text.indexOf('\n', start)
    if ((end === -1 ? text.length : end) - start > MAX_LINE_CHARS) return true
    if (end === -1) return false
    start = end + 1
  }
}

/** The block as coloured runs, or `null` to show it plain. */
export function codeRuns(text: string, lang: string, now: () => number = () => performance.now()): CodeRun[] | null {
  const name = grammarFor(lang)
  const grammar = name === null ? undefined : Prism.languages[name]
  if (name === null || grammar === undefined || text.length > MAX_COLOURED_CHARS) return null
  if (text.length >= (slowFrom.get(name) ?? Infinity) || hasLongLine(text)) return null
  const out: CodeRun[] = []
  const start = now()
  flatten(Prism.tokenize(text, grammar), null, OVERRIDES.get(name), out)
  const elapsed = now() - start
  const slow = text.length > MIN_SLOW_CHARS && elapsed > SLOW_MS && elapsed > text.length * SLOW_MS_PER_CHAR
  if (!warm.has(name)) warm.add(name)
  else if (!slow) struck.delete(name)
  else if (!struck.has(name)) struck.add(name)
  else slowFrom.set(name, Math.min(text.length, slowFrom.get(name) ?? Infinity))
  return out
}
