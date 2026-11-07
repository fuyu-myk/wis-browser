/**
 * Images reaching the canvas: pasted while no field has the keys, dropped, or
 * picked through "Add image…". A paste lands under the pointer while it is
 * over the canvas, else in the middle of the view.
 */

import { useEffect, useRef, type DragEvent, type RefObject } from 'react'

import { isImageFile } from '@/features/canvas/lib/canvasImages'

import { typing } from '@/features/canvas/components/dom'

type Point = { x: number; y: number }
export type OnImages = (files: readonly File[], at: Point) => void

const carriesFiles = (e: DragEvent) => e.dataTransfer.types.includes('Files')

export function useImageInput(
  viewport: RefObject<HTMLElement>,
  canvasPoint: (clientX: number, clientY: number) => Point,
  onImages: OnImages,
) {
  const pointer = useRef<Point | null>(null)
  const picker = useRef<HTMLInputElement | null>(null)
  const latest = useRef({ canvasPoint, onImages })
  latest.current = { canvasPoint, onImages }

  useEffect(() => {
    const el = viewport.current
    if (!el) return
    const move = (e: PointerEvent) => {
      pointer.current = { x: e.clientX, y: e.clientY }
    }
    const leave = () => {
      pointer.current = null
    }
    const paste = (e: ClipboardEvent) => {
      if (typing(e.target) || !e.clipboardData) return
      const files = [...e.clipboardData.files].filter(isImageFile)
      if (files.length === 0) return
      e.preventDefault()
      const rect = el.getBoundingClientRect()
      const at = pointer.current ?? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
      latest.current.onImages(files, latest.current.canvasPoint(at.x, at.y))
    }
    el.addEventListener('pointermove', move, { passive: true })
    el.addEventListener('pointerleave', leave)
    window.addEventListener('paste', paste)
    return () => {
      el.removeEventListener('pointermove', move)
      el.removeEventListener('pointerleave', leave)
      window.removeEventListener('paste', paste)
    }
  }, [viewport])

  return useRef({
    onDragOver(e: DragEvent<HTMLElement>) {
      if (!carriesFiles(e)) return
      e.preventDefault()
      e.dataTransfer.dropEffect = 'copy'
    },
    onDrop(e: DragEvent<HTMLElement>) {
      if (!carriesFiles(e)) return
      e.preventDefault()
      latest.current.onImages([...e.dataTransfer.files], latest.current.canvasPoint(e.clientX, e.clientY))
    },
    pick(at: Point) {
      const input = document.createElement('input')
      input.type = 'file'
      input.accept = 'image/*'
      input.multiple = true
      picker.current = input
      input.addEventListener('change', () => latest.current.onImages([...(input.files ?? [])], at), { once: true })
      input.click()
    },
  }).current
}
