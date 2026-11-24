import { useEffect, useRef, type RefObject } from 'react'

import type { PetSize } from '@/bindings/types'
import { coatById } from '@/features/launchpad-pet/lib/coats'
import { startPet, type PetHandle } from '@/features/launchpad-pet/lib/engine'

/** Cell sizes in CSS pixels. */
export const PET_CELLS: Readonly<Record<PetSize, number>> = { small: 3.5, medium: 4.5, large: 5.5 }

/** What the animal walks around on the launchpad. */
const OBSTACLES = '.kb-hero .brand-row, .kb-hero .tagline, .kb-omnisearch, .kb-quicklink'

interface LaunchpadPetProps {
  coatId: string
  size: PetSize
  /** The launchpad it lives on. */
  hostRef: RefObject<HTMLElement>
}

/** Loaded on demand, so the drawing code stays out of the main bundle until an animal is picked. */
export default function LaunchpadPet({ coatId, size, hostRef }: LaunchpadPetProps) {
  const layerRef = useRef<HTMLDivElement>(null)
  const handleRef = useRef<PetHandle | null>(null)
  const coat = coatById(coatId)
  const live = coat !== null
  const latest = useRef({ coat, size })
  latest.current = { coat, size }

  useEffect(() => {
    const layer = layerRef.current, host = hostRef.current, start = latest.current
    if (!live || !layer || !host || !start.coat) return
    const handle = startPet({ layer, host, obstacleSelector: OBSTACLES, coat: start.coat, cell: PET_CELLS[start.size] })
    handleRef.current = handle
    return () => {
      handle.stop()
      handleRef.current = null
    }
  }, [hostRef, live])

  useEffect(() => {
    if (coat) handleRef.current?.setCoat(coat)
  }, [coat])

  useEffect(() => {
    handleRef.current?.setCell(PET_CELLS[size])
  }, [size])

  if (!coat) return null
  return <div ref={layerRef} className="kb-pet" aria-hidden="true" />
}
