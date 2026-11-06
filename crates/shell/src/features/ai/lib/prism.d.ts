declare module 'prismjs/components/prism-core.js' {
  export interface Token {
    type: string
    content: TokenStream
    alias?: string | string[]
  }
  export type TokenStream = string | Token | (string | Token)[]
  export type Grammar = Record<string, unknown>

  const Prism: {
    languages: Record<string, Grammar | undefined>
    tokenize: (text: string, grammar: Grammar) => (string | Token)[]
  }
  export default Prism
}
