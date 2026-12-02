/**
 * Draws the bundled folder/workspace glyphs (`glyphPaths.ts`) as lines or
 * filled, and encoded icon references.
 */

import type { ReactNode } from 'react'

import { ICON_GLYPHS, LINE_ONLY_GLYPHS } from '@/features/workspaces/lib/glyphPaths'

interface GlyphIconProps {
  name: string
  filled?: boolean
  size?: number
}

/** A registry glyph; unknown names render nothing. */
export function GlyphIcon({ name, filled = false, size = 14 }: GlyphIconProps) {
  const paths = ICON_GLYPHS[name]
  if (!paths) return null
  const fill = filled && !LINE_ONLY_GLYPHS.has(name)
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={fill ? 'currentColor' : 'none'}
      stroke="currentColor"
      strokeWidth={fill ? 0 : 2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      {paths.map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  )
}

/** Render an encoded icon reference, or null when unset/unknown. */
export function renderIconRef(icon: string | null | undefined, size = 14): ReactNode {
  if (!icon) return null
  if (icon.startsWith('glyph-fill:')) {
    return <GlyphIcon name={icon.slice('glyph-fill:'.length)} filled size={size} />
  }
  if (icon.startsWith('glyph:')) {
    return <GlyphIcon name={icon.slice('glyph:'.length)} size={size} />
  }
  if (icon.startsWith('emoji:')) {
    return (
      <span className="kb-icon-emoji" style={{ fontSize: size }} aria-hidden>
        {icon.slice('emoji:'.length)}
      </span>
    )
  }
  return null
}
