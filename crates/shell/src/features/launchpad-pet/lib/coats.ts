/** The animals and coats the launchpad can draw. Ids mirror `PET_COATS` in the Rust core. */

export type Animal = 'cat' | 'dog' | 'fox' | 'rabbit' | 'duck'

/**
 * The parts a figure is drawn in:
 * 
 * - a body
 * - b chest and belly
 * - c shade and far legs
 * - e eye
 * - f paws
 * - h head
 * - k tan or rust points
 * - m muzzle or mask, n nose
 * - o bill
 * - p inner ear
 * - r ears or neck ring
 * - s stripes, spots or rings
 * - t tail
 * - w wing
 */
export type Role = 'a' | 'b' | 'c' | 'e' | 'f' | 'h' | 'k' | 'm' | 'n' | 'p' | 'r' | 's' | 't' | 'w'
export type Palette = Partial<Record<Role, string>>

export type EarKind = 'point' | 'flop' | 'round'
export type TailKind = 'up' | 'brush' | 'thick' | 'curl' | 'stub' | 'none'

/** How a breed's figure differs from its animal's. Body and head are `[x, y, rx, ry]` in cells. */
export interface Shape {
  pattern?: 'stripes' | 'spots'
  points?: boolean
  marks?: 'pallas' | 'urajiro' | 'tan' | 'doberman'
  fluff?: number
  legScale?: number
  ear?: { kind?: EarKind; h?: number; w?: number; tip?: boolean }
  tail?: TailKind
  tailW?: number
  body?: readonly [number, number, number, number]
  head?: readonly [number, number, number, number]
}

export interface Coat {
  id: string
  animal: Animal
  name: string
  shape: Shape
  palette: Palette
}

export const ANIMALS: readonly Animal[] = ['cat', 'dog', 'fox', 'rabbit', 'duck']
export const ANIMAL_NAMES: Readonly<Record<Animal, string>> = {
  cat: 'Cat', dog: 'Dog', fox: 'Fox', rabbit: 'Rabbit', duck: 'Duck',
}

const coat = (animal: Animal, id: string, name: string, palette: Palette, shape: Shape = {}): Coat => ({
  id: `${animal}/${id}`,
  animal,
  name,
  shape,
  palette,
})

const SHIBA_EARS = { kind: 'point', h: 3.0, w: 2.8 } as const

export const COATS: readonly Coat[] = [
  coat('cat', 'grey-tabby', 'Grey tabby', {
    a: '#a7b0bc', b: '#e9ecf1', c: '#5c6470', s: '#5a626e', p: '#f2a8ba', e: '#a8e26a', n: '#f28fa3',
  }, { pattern: 'stripes' }),
  coat('cat', 'ginger', 'Ginger', {
    a: '#ea9651', b: '#f8e1c4', c: '#a85c27', s: '#b5581f', p: '#f4b3a8', e: '#c6f07c', n: '#f28fa3',
  }, { pattern: 'stripes' }),
  coat('cat', 'tuxedo', 'Tuxedo', {
    a: '#4b505b', b: '#f2f2f2', c: '#2b2f37', f: '#f2f2f2', m: '#f2f2f2', p: '#e89aac', e: '#f4d35e', n: '#f28fa3',
  }),
  coat('cat', 'siamese', 'Siamese', {
    a: '#efe3cf', b: '#f7efe2', c: '#6a4c3c', r: '#4a3428', f: '#4a3428', t: '#4a3428', m: '#4a3428', p: '#7a5a4a',
    e: '#7fb6f0', n: '#2e221c',
  }, { points: true }),
  coat('cat', 'ragdoll', 'Ragdoll', {
    a: '#f1ebe2', b: '#ffffff', c: '#9a8878', r: '#8b7262', t: '#8b7262', m: '#a08676', f: '#ffffff', p: '#e8b8c0',
    e: '#7fb6f0', n: '#e89aac',
  }, { points: true, fluff: 1 }),
  coat('cat', 'pallas', "Pallas's cat", {
    a: '#a9a196', b: '#dcd5c9', c: '#5b544c', s: '#36312d', r: '#8a8178', p: '#5b544c', m: '#ece6db', e: '#d9c65a',
    n: '#36312d',
  }, { fluff: 1.4, ear: { kind: 'round' }, tail: 'thick', marks: 'pallas', head: [24.4, 10.4, 4.6, 3.3] }),
  coat('dog', 'beagle', 'Beagle', {
    a: '#c98d4f', b: '#f2e4cf', c: '#6b4426', r: '#6b4426', f: '#f2e4cf', e: '#2a1f18', n: '#2a1a12',
  }),
  coat('dog', 'golden', 'Golden', {
    a: '#e3b56d', b: '#f7e8c8', c: '#ad7a34', r: '#d6a259', e: '#3b2a17', n: '#3b2a17',
  }, { tailW: 2.4 }),
  coat('dog', 'spotty', 'Spotty', {
    a: '#f1f0ec', b: '#ffffff', c: '#b9b8b2', s: '#2f2f33', r: '#2f2f33', e: '#2f2f33', n: '#2f2f33',
  }, { pattern: 'spots' }),
  coat('dog', 'corgi', 'Corgi', {
    a: '#d9893f', b: '#fbf3e6', c: '#8c5524', f: '#fbf3e6', m: '#fbf3e6', p: '#f2c2a8', e: '#2a1f18', n: '#2a1f18',
  }, { legScale: 0.55, body: [13.2, 0, 9.4, 4.6], ear: { kind: 'point', h: 4.6, w: 3.6 }, tail: 'none' }),
  coat('dog', 'shiba', 'Shiba', {
    a: '#d98a3d', b: '#f8ecd9', c: '#8a5122', f: '#f3e2c8', p: '#f2c4a0', e: '#2a1f18', n: '#2a1f18',
  }, { ear: SHIBA_EARS, tail: 'curl', marks: 'urajiro' }),
  coat('dog', 'shiba-black-tan', 'Black and tan Shiba', {
    a: '#4b4442', b: '#f3ece2', c: '#2a2524', k: '#c8874a', f: '#c8874a', m: '#f3ece2', p: '#c8874a', e: '#a8743c',
    n: '#111111',
  }, { ear: SHIBA_EARS, tail: 'curl', marks: 'tan' }),
  coat('dog', 'doberman', 'Doberman', {
    a: '#4b4442', b: '#4b4442', c: '#2a2524', k: '#b8692f', f: '#b8692f', m: '#b8692f', p: '#b8692f', e: '#a8743c',
    n: '#111111',
  }, {
    legScale: 1.3, body: [13.6, 0, 8.2, 3.8], ear: { kind: 'point', h: 4.8, w: 1.9 }, tail: 'stub',
    marks: 'doberman',
  }),
  coat('fox', 'red', 'Red', {
    a: '#e8773a', b: '#f7ece0', c: '#4a2a1c', f: '#3a2116', p: '#f3c3a8', e: '#2b1a12', n: '#2b1a12',
  }),
  coat('fox', 'arctic', 'Arctic', {
    a: '#e8edf2', b: '#ffffff', c: '#8b95a1', f: '#b9c2cc', p: '#d7dde4', e: '#3a4250', n: '#3a4250',
  }),
  coat('fox', 'silver', 'Silver', {
    a: '#8f969f', b: '#eceef1', c: '#3d424a', f: '#2b2f35', p: '#c9ced5', e: '#1f2329', n: '#1f2329',
  }),
  coat('rabbit', 'grey', 'Grey', {
    a: '#d6d0c9', b: '#fbf8f4', c: '#8f8780', e: '#3a2a2a', p: '#f2a8ba', n: '#f2a8ba',
  }),
  coat('rabbit', 'brown', 'Brown', {
    a: '#b48a63', b: '#f3e6d6', c: '#6e4f35', e: '#2a1c12', p: '#f0b0b8', n: '#f0b0b8',
  }),
  coat('rabbit', 'snow', 'Snow', {
    a: '#f7f5f2', b: '#ffffff', c: '#c9c2ba', e: '#b03a48', p: '#f4b6c4', n: '#f4b6c4',
  }),
  coat('duck', 'white', 'White', {
    a: '#f3f1ea', w: '#dedad0', c: '#9c978d', n: '#f29a3a', f: '#f29a3a', e: '#26262c',
  }),
  coat('duck', 'duckling', 'Duckling', {
    a: '#f6d24a', w: '#f9e07c', c: '#cfa52a', n: '#f2923a', f: '#f2923a', e: '#2b2618',
  }),
  coat('duck', 'grey', 'Grey', { a: '#c9c7c2', w: '#a9a69f', c: '#6f6b64', n: '#e9a03f', f: '#e9a03f', e: '#1f1f24' }),
  coat('duck', 'mallard', 'Mallard', {
    h: '#2e8a57', r: '#f3f3ee', b: '#7a4a33', a: '#b9b4ab', w: '#8d877c', s: '#3b5fb8', t: '#2a2a2e', n: '#e8c547',
    f: '#f0913a', e: '#101014', c: '#6a655d',
  }),
]

const BY_ID = new Map(COATS.map((c) => [c.id, c]))

export function coatById(id: string): Coat | null {
  return BY_ID.get(id) ?? null
}

export function coatsOf(animal: Animal): Coat[] {
  return COATS.filter((c) => c.animal === animal)
}

const FALLBACK: Readonly<Record<Role, Role>> = {
  a: 'a', b: 'a', c: 'a', e: 'c', f: 'a', h: 'a', k: 'b', m: 'b', n: 'c', p: 'b', r: 'a', s: 'c', t: 'a', w: 'a',
}
const DUCK_FALLBACK: Partial<Record<Role, Role>> = { r: 'h', s: 'w' }

/** The colour a coat paints a part in, borrowing the nearest part it defines. */
export function colourOf(c: Coat, role: Role): string {
  let key = role
  for (let i = 0; i < 4 && !c.palette[key]; i++) key = (c.animal === 'duck' && DUCK_FALLBACK[key]) || FALLBACK[key]
  return c.palette[key] ?? c.palette.a ?? '#888888'
}

/** The colour that stands for a coat in pickers. */
export function swatchOf(c: Coat): string {
  return c.palette.h ?? colourOf(c, 'a')
}
