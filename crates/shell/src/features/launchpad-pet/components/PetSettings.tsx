import { lazy, Suspense } from 'react'

import type { LaunchpadPet, PetSize, UserSettings, UserSettingsPatch } from '@/bindings/types'
import { Segmented } from '@/components/controls'
import { SettingsGroup } from '@/components/SettingsGroup'
import { ANIMAL_NAMES, ANIMALS, coatById, coatsOf, type Animal } from '@/features/launchpad-pet/lib/coats'

const CoatPicker = lazy(() => import('@/features/launchpad-pet/components/CoatPicker'))

type Choice = Animal | 'off'

const ANIMAL_OPTIONS: ReadonlyArray<{ value: Choice; label: string }> = [
  { value: 'off', label: 'Off' },
  ...ANIMALS.map((a) => ({ value: a, label: ANIMAL_NAMES[a] })),
]
const SIZE_OPTIONS: ReadonlyArray<{ value: PetSize; label: string }> = [
  { value: 'small', label: 'Small' },
  { value: 'medium', label: 'Medium' },
  { value: 'large', label: 'Large' },
]

interface PetSettingsProps {
  settings: UserSettings
  onUpdate: (patch: UserSettingsPatch) => void
}

export function PetSettings({ settings, onUpdate }: PetSettingsProps) {
  const pet = settings.launchpad_pet
  const coat = coatById(pet.coat)
  const set = (next: Partial<LaunchpadPet>) => onUpdate({ launchpad_pet: { ...pet, ...next } })
  const pick = (choice: Choice) => {
    if (choice === 'off') set({ coat: '' })
    else if (coat?.animal !== choice) set({ coat: coatsOf(choice)[0].id })
  }

  return (
    <SettingsGroup caption="Launchpad pets">
      <div className="row">
        <div className="l">
          <span>Pet</span>
          <span>
            Wanders the launchpad and naps when left alone. Click close by and it runs off; further away and it
            comes to look.
          </span>
        </div>
        <Segmented value={coat?.animal ?? 'off'} onChange={pick} options={ANIMAL_OPTIONS} ariaLabel="Launchpad animal" />
      </div>
      {coat && (
        <>
          <div className="row">
            <div className="l">
              <span>Coat</span>
              <span>{coatsOf(coat.animal).length} to choose from.</span>
            </div>
          </div>
          <Suspense fallback={<div className="kb-pet-coats" aria-hidden="true" />}>
            <CoatPicker animal={coat.animal} value={coat.id} onChange={(id) => set({ coat: id })} />
          </Suspense>
          <div className="row">
            <div className="l">
              <span>Size</span>
              <span>How large it is drawn.</span>
            </div>
            <Segmented
              value={pet.size}
              onChange={(size) => set({ size })}
              options={SIZE_OPTIONS}
              ariaLabel="Animal size"
            />
          </div>
        </>
      )}
    </SettingsGroup>
  )
}
