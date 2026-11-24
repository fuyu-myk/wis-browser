import { onRadioKey, radioTabIndex } from '@/components/controls'
import { cx } from '@/lib/cx'
import { SCENE_LIST } from '@/features/scenes/lib/catalogue'

interface ScenePickerProps {
  value: string
  onChange: (sceneId: string) => void
}

const IDS = SCENE_LIST.map((s) => s.id)

/** Every scene as a tile of its backdrop's colours and its name. */
export function ScenePicker({ value, onChange }: ScenePickerProps) {
  return (
    <div
      role="radiogroup"
      aria-label="Scene"
      className="kb-scene-tiles"
      onKeyDown={(e) => onRadioKey(e, IDS, value, onChange)}
    >
      {SCENE_LIST.map((s) => (
        <button
          key={s.id}
          type="button"
          role="radio"
          aria-checked={s.id === value}
          tabIndex={radioTabIndex(IDS, value, s.id)}
          className={cx('kb-scene-tile', { on: s.id === value })}
          onClick={() => onChange(s.id)}
        >
          <span className="kb-scene-tile-swatch" style={{ background: s.backdrop }} aria-hidden="true" />
          <span>{s.name}</span>
        </button>
      ))}
    </div>
  )
}
