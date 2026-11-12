/** Matches Rust's `MIN_PASSPHRASE_CHARS`, trimmed and counted in characters as Rust does. */
export const MIN_PASSPHRASE_CHARS = 12

const OUTER_SPACE = /^\p{White_Space}+|\p{White_Space}+$/gu

export function passphraseTooShort(passphrase: string): boolean {
  return [...passphrase.replace(OUTER_SPACE, '')].length < MIN_PASSPHRASE_CHARS
}
