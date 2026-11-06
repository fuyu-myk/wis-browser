/** Prism highlights every matching element on the page at load unless this
 *  is in place before prism-core runs, so `codeTokens` imports it first. */
export const prismOptions = { manual: true }

;(globalThis as { Prism?: typeof prismOptions }).Prism = prismOptions
