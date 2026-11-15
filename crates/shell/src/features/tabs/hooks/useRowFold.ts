import { useCallback, useLayoutEffect, useRef, type RefObject } from 'react'

import type { TabId } from '@/bindings/types'
import {
  ROW_FOLD_ID,
  foldRemaining,
  foldRow,
  riseAhead,
  type FoldKind,
} from '@/features/tabs/lib/rowFold'
import { markScrollEdges } from '@/lib/scrollEdges'

interface RowFold {
  fold: (id: TabId) => void
  /** How far `el` will still rise once the folds above it finish. */
  riseAbove: (el: HTMLElement) => number
}

/** Folds closing rows in the sidebar list, and unfolds any whose tab stayed. */
export function useRowFold(
  rootRef: RefObject<HTMLElement | null>,
  closingIds: ReadonlySet<TabId>,
): RowFold {
  const foldsRef = useRef<Map<TabId, FoldKind>>(new Map())
  const rowOf = useCallback(
    (id: TabId) => rootRef.current?.querySelector<HTMLElement>(`[data-tab-id="${id}"]`) ?? null,
    [rootRef],
  )
  const fold = useCallback(
    (id: TabId) => {
      const row = rowOf(id)
      const kind = row ? foldRow(row) : null
      if (!row || !kind) return
      foldsRef.current.set(id, kind)
      const folding = row.getAnimations().find((a) => a.id === ROW_FOLD_ID)
      folding?.finished.then(
        () => rootRef.current && markScrollEdges(rootRef.current, 'y'),
        () => undefined,
      )
    },
    [rowOf, rootRef],
  )
  useLayoutEffect(() => {
    for (const id of foldsRef.current.keys()) {
      if (closingIds.has(id)) continue
      foldsRef.current.delete(id)
      for (const a of rowOf(id)?.getAnimations() ?? []) {
        if (a.id === ROW_FOLD_ID) a.cancel()
      }
    }
  }, [closingIds, rowOf])
  const riseAbove = useCallback(
    (el: HTMLElement) => {
      const folds: { top: number; remaining: number }[] = []
      for (const [id, kind] of foldsRef.current) {
        const row = kind === 'fold' ? rowOf(id) : null
        if (!row || row.closest('.kb-foldwrap:not(.is-open)')) continue
        const rect = row.getBoundingClientRect()
        const list = row.parentElement
        const gap = list ? parseFloat(getComputedStyle(list).rowGap) || 0 : 0
        const margin = parseFloat(getComputedStyle(row).marginBottom) || 0
        folds.push({ top: rect.top, remaining: foldRemaining(rect.height, margin, gap) })
      }
      return riseAhead(el.getBoundingClientRect().top, folds)
    },
    [rowOf],
  )
  return { fold, riseAbove }
}
