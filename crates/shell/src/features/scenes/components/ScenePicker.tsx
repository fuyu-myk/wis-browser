import { onRadioKey, radioTabIndex } from '@/components/controls'
import type { SceneFileInfo } from '@/bindings/types'
import { cx } from '@/lib/cx'
import { SCENE_LIST } from '@/features/scenes/lib/catalogue'
import { DROP_BACKDROP } from '@/features/scenes/lib/dropins'

interface ScenePickerProps {
  value: string
  onChange: (sceneId: string) => void
  /** Drop-in scenes, after the built-in ones. */
  files: readonly SceneFileInfo[]
}

/** Every scene as a tile of its backdrop's colours and its name. */
export function ScenePicker({ value, onChange, files }: ScenePickerProps) {
  const tiles = [
    ...SCENE_LIST.map((s) => ({ id: s.id, name: s.name, backdrop: s.backdrop })),
    ...files.map((f) => ({ id: f.id, name: f.name, backdrop: DROP_BACKDROP })),
  ]
  const ids = tiles.map((t) => t.id)
  return (
    <div
      role="radiogroup"
      aria-label="Scene"
      className="kb-scene-tiles"
      onKeyDown={(e) => onRadioKey(e, ids, value, onChange)}
    >
      {tiles.map((t) => (
        <button
          key={t.id}
          type="button"
          role="radio"
          aria-checked={t.id === value}
          tabIndex={radioTabIndex(ids, value, t.id)}
          className={cx('kb-scene-tile', { on: t.id === value })}
          onClick={() => onChange(t.id)}
        >
          <span className="kb-scene-tile-swatch" style={{ background: t.backdrop }} aria-hidden="true" />
          <span>{t.name}</span>
        </button>
      ))}
    </div>
  )
}
