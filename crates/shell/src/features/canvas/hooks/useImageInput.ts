/**
 * Images, documents and spreadsheets reaching the canvas: pasted while no field
 * has the keys, dropped, or picked through "Add image or file…". A paste lands under the pointer while it is
 * over the canvas, else in the middle of the view.
 */

import { useEffect, useRef, type DragEvent, type RefObject } from 'react'

import { isDeckFile } from '@/features/canvas/lib/canvasDeck'
import { isImageFile } from '@/features/canvas/lib/canvasImages'
import { isTableFile } from '@/features/canvas/lib/canvasTable'
import { pasteSpot } from '@/features/canvas/hooks/useViewportPointer'

import { typing } from '@/features/canvas/components/dom'

type Point = { x: number; y: number }
export type OnImages = (files: readonly File[], at: Point) => void

const carriesFiles = (e: DragEvent) => e.dataTransfer.types.includes('Files')

export function useImageInput(
  viewport: RefObject<HTMLElement>,
  pointer: RefObject<Point | null>,
  canvasPoint: (clientX: number, clientY: number) => Point,
  onImages: OnImages,
) {
  const picker = useRef<HTMLInputElement | null>(null)
  const latest = useRef({ canvasPoint, onImages })
  latest.current = { canvasPoint, onImages }

  useEffect(() => {
    const el = viewport.current
    if (!el) return
    const paste = (e: ClipboardEvent) => {
      if (typing(e.target) || !e.clipboardData) return
      const files = [...e.clipboardData.files].filter((f) => isImageFile(f) || isDeckFile(f) || isTableFile(f))
      if (files.length === 0) return
      e.preventDefault()
      const at = pasteSpot(el, pointer.current)
      latest.current.onImages(files, latest.current.canvasPoint(at.x, at.y))
    }
    window.addEventListener('paste', paste)
    return () => window.removeEventListener('paste', paste)
  }, [viewport, pointer])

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
      input.accept = [
        'image/*,application/pdf,.pdf',
        'application/vnd.openxmlformats-officedocument.presentationml.presentation,.pptx,application/vnd.ms-powerpoint,.ppt,.pps,.pot',
        'application/vnd.openxmlformats-officedocument.wordprocessingml.document,.docx,application/msword,.doc',
        'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,.xlsx,.xlsm,.xlsb,application/vnd.ms-excel,.xls',
        'application/vnd.oasis.opendocument.spreadsheet,.ods,text/csv,.csv,text/tab-separated-values,.tsv',
      ].join(',')
      input.multiple = true
      picker.current = input
      input.addEventListener('change', () => latest.current.onImages([...(input.files ?? [])], at), { once: true })
      input.click()
    },
  }).current
}
