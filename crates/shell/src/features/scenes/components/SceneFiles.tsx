import { useEffect, useRef, useState, type DragEvent, type ReactNode } from 'react'
import { useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { SceneFileInfo } from '@/bindings/types'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { SCENE_FILES_KEY } from '@/features/scenes/hooks/useSceneFiles'
import {
  contentName, lostReason, markChecked, MAX_REEL_BYTES, MAX_SHADER_BYTES, shaderProblem,
} from '@/features/scenes/lib/dropins'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'

interface SceneFilesProps {
  selected: string
  files: readonly SceneFileInfo[]
  onAdded: (id: string) => void
  onRemoving: () => void
  onRemoved: () => void
  children: ReactNode
}

const carriesFiles = (e: DragEvent) => e.dataTransfer.types.includes('Files')

/**
 * Adding `.wisscene` files, from a file picker or dropped on the scenes, and removing the picked one. A file is
 * read and its shader compiled before Wis keeps it. One file at a time; keyed by workspace, so an add still running
 * when the workspace changes keeps the file but picks it nowhere.
 */
export function SceneFiles({ selected, files, onAdded, onRemoving, onRemoved, children }: SceneFilesProps) {
  const qc = useQueryClient()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [over, setOver] = useState(false)
  const busyRef = useRef(false)
  const mounted = useRef(true)
  const depth = useRef(0)
  const picked = files.find((f) => f.id === selected)
  const lost = picked ? lostReason(picked) : null
  const stalled = picked && lost !== null ? `${picked.name} ${lost}\nAdd a fixed file to draw it.` : ''

  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  /** Runs `job` unless another is running; the error it gives, if any, is shown. */
  async function exclusive(job: () => Promise<string | null>): Promise<void> {
    if (busyRef.current) return
    busyRef.current = true
    setBusy(true)
    setError('')
    try {
      const problem = await job()
      if (problem && mounted.current) setError(problem)
    } finally {
      busyRef.current = false
      if (mounted.current) setBusy(false)
    }
  }

  const add = (file: File) => exclusive(async () => {
    const cap = file.name.toLowerCase().endsWith('.wisreel') ? MAX_REEL_BYTES : MAX_SHADER_BYTES
    if (file.size > cap) return `${file.name} is larger than ${cap >= 1024 * 1024 ? '1 MB' : `${cap / 1024} KB`}.`
    try {
      const text = await file.text()
      const content = await commands.checkSceneFile(text)
      const problem = 'shader' in content ? await shaderProblem(content.shader) : null
      if (problem) return `${contentName(content)} ${problem}`
      const kept = await commands.addSceneFile(text)
      if ('shader' in content) markChecked(kept)
      await qc.invalidateQueries({ queryKey: SCENE_FILES_KEY })
      if (mounted.current) onAdded(kept.id)
      return null
    } catch (err: unknown) {
      return `${file.name}: ${errorMessage(err)}`
    }
  })

  function choose(): void {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = '.wisscene,.wisreel'
    input.addEventListener('change', () => {
      const file = input.files?.[0]
      if (file) void add(file)
    }, { once: true })
    input.click()
  }

  const remove = () => {
    setConfirming(false)
    if (!picked) return
    void exclusive(async () => {
      onRemoving()
      try {
        await commands.removeSceneFile(picked.id)
        await qc.invalidateQueries({ queryKey: SCENE_FILES_KEY })
        if (mounted.current) onRemoved()
        return null
      } catch (err: unknown) {
        return errorMessage(err)
      }
    })
  }

  return (
    <div
      className={cx('kb-scene-files', { over })}
      onDragEnter={(e) => {
        if (!carriesFiles(e)) return
        depth.current += 1
        setOver(true)
      }}
      onDragOver={(e) => {
        if (!carriesFiles(e)) return
        e.preventDefault()
        e.dataTransfer.dropEffect = busy ? 'none' : 'copy'
      }}
      onDragLeave={(e) => {
        if (!carriesFiles(e)) return
        depth.current = Math.max(0, depth.current - 1)
        if (depth.current === 0) setOver(false)
      }}
      onDrop={(e) => {
        if (!carriesFiles(e)) return
        e.preventDefault()
        depth.current = 0
        setOver(false)
        const file = e.dataTransfer.files[0]
        if (file) void add(file)
      }}
    >
      {children}
      <div className="kb-scene-files-bar">
        <button type="button" className="kb-ws-bg-add" onClick={choose} disabled={busy}>
          Add scene file…
        </button>
        {picked && (
          <button type="button" className="kb-ws-bg-add" onClick={() => setConfirming(true)} disabled={busy}>
            Remove {picked.name}…
          </button>
        )}
        <span className="kb-scene-files-hint">or drop a .wisscene or .wisreel file here</span>
      </div>
      <p className="kb-scene-files-error" role="alert">
        {error || stalled}
      </p>
      <ConfirmDialog
        open={confirming}
        title={`Remove ${picked?.name ?? 'this scene'}?`}
        message="Workspaces showing it go back to their theme's background."
        confirmLabel="Remove"
        danger
        onConfirm={remove}
        onCancel={() => setConfirming(false)}
      />
    </div>
  )
}
