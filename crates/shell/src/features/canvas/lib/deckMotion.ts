/**
 * How slides and their parts come and go while presenting: which part
 * moves at a step, and the frames and timing a part or a slide moves through.
 */

import type { Motion, Side, SlideLayer, SlideTransition } from '@/features/canvas/lib/cardDeck'

/** A part's motion at a step, and whether it brings the part or takes it. */
export interface PartMotion {
  motion: Motion
  entering: boolean
}

/** What moves a part when `step` clicks have played; none when it just shows or hides. */
export function partMotion(layer: SlideLayer, step: number): PartMotion | null {
  if (layer.from === step && layer.enter) return { motion: layer.enter, entering: true }
  if (layer.until === step && layer.leave) return { motion: layer.leave, entering: false }
  return null
}

export interface Played {
  frames: Keyframe[]
  timing: KeyframeAnimationOptions
}

const MOVING: ReadonlySet<Motion['effect']> = new Set(['fly', 'wipe', 'zoom'])
const round = (n: number) => Math.round(n * 100) / 100

/** How far a part `at` the slide's left and top, `size` across, moves to sit just past the edge `toward` names. */
const past = (toward: number, at: number, size: number) =>
  toward < 0 ? -(at + size) / size : toward > 0 ? (1 - at) / size : 0

/** A wipe's hiding edge: the named side cut away whole. */
function cut([x, y]: Side): string {
  const sides = [y < 0, x > 0, y > 0, x < 0].map((gone) => (gone ? '100%' : '0%'))
  return `inset(${sides.join(' ')})`
}

/** Where a motion starts or ends away from the part's place, and the place itself. */
function poses(motion: Motion, [x, y, w, h]: SlideLayer['at'], entering: boolean): [Keyframe, Keyframe] {
  switch (motion.effect) {
    case 'appear':
      return [{ visibility: 'hidden' }, { visibility: 'visible' }]
    case 'fade':
      return [{ opacity: 0 }, { opacity: 1 }]
    case 'fly': {
      const [sx, sy] = motion.side
      const far = `translate(${round(past(sx, x, w) * 100)}%, ${round(past(sy, y, h) * 100)}%)`
      return [{ transform: far }, { transform: 'translate(0%, 0%)' }]
    }
    case 'wipe': {
      const [sx, sy] = motion.side
      return [{ clipPath: cut(entering ? [-sx, -sy] : [sx, sy]) }, { clipPath: 'inset(0% 0% 0% 0%)' }]
    }
    case 'zoom': {
      const fade = (opacity: number) => (motion.fade ? { opacity } : {})
      return [
        { transform: `scale(${round(motion.scale)})`, ...fade(0) },
        { transform: 'scale(1)', ...fade(1) },
      ]
    }
  }
}

/**
 * The frames a part moves through to come (`entering`) or go, from its
 * place `at` on the slide. It holds the first frame from the click until it
 * starts. With motion `still`, what would move fades instead.
 */
export function motionFrames(motion: Motion, at: SlideLayer['at'], entering: boolean, still: boolean): Played {
  const played: Motion = still && MOVING.has(motion.effect) ? { effect: 'fade', at: motion.at, dur: motion.dur } : motion
  const [far, near] = poses(played, at, entering)
  const frames = entering ? [far, near] : [near, far].map((pose) => ({ ...pose, visibility: 'visible' }))
  const duration = played.effect === 'appear' ? 0 : played.dur
  return { frames, timing: { delay: played.at, duration, fill: 'backwards', easing: 'linear' } }
}

/** The frames a slide comes on through, and those the slide before leaves through when it moves too. */
export interface Passing {
  incoming: Keyframe[]
  outgoing: Keyframe[] | null
  timing: KeyframeAnimationOptions
}

/** How a slide comes on over the one before. */
export function transitionFrames(transition: SlideTransition, still: boolean): Passing {
  const timing = { duration: transition.dur }
  if (transition.effect === 'fade' || still) {
    return { incoming: [{ opacity: 0 }, { opacity: 1 }], outgoing: null, timing: { ...timing, easing: 'linear' } }
  }
  const [x, y] = transition.toward
  if (transition.effect === 'wipe') {
    return {
      incoming: [{ clipPath: cut(transition.toward) }, { clipPath: 'inset(0% 0% 0% 0%)' }],
      outgoing: null,
      timing: { ...timing, easing: 'linear' },
    }
  }
  const at = (dx: number, dy: number) => ({ transform: `translate(${dx * 100}%, ${dy * 100}%)` })
  return {
    incoming: [at(-x, -y), at(0, 0)],
    outgoing: [at(0, 0), at(x, y)],
    timing: { ...timing, easing: 'ease-in-out' },
  }
}
