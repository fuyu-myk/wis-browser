import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from 'react'
import { createPortal } from 'react-dom'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type {
  AccentColor,
  BrowserState,
  Container,
  ContainerId,
  Workspace,
  WorkspaceId,
} from '@/bindings/types'
import { cx } from '@/lib/cx'
import { errorMessage } from '@/lib/errors'
import { showToast } from '@/lib/toast'
import { motionStill } from '@/lib/motion'
import { PlusIcon, XIcon } from '@/lib/icons'
import { ColorPicker } from '@/components/controls'
import { IconPicker } from '@/features/workspaces/components/IconPicker'
import { renderIconRef } from '@/features/workspaces/lib/iconGlyphs'
import {
  containerOnlyFor,
  isPrivate,
  linkableContainers,
} from '@/features/workspaces/lib/containers'
import { WisMark } from '@/components/WisMark'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { usePendingRename } from '@/features/workspaces/hooks/usePendingRename'
import { accentName } from '@/lib/accents'

interface WorkspacePillProps {
  state: BrowserState
  /** Notified whenever the popover open state flips. */
  onOpenChange?: (open: boolean) => void
}

const ACCENTS: AccentColor[] = [
  'primary',
  'mint',
  'rose',
  'sun',
  'lila',
  'gray',
  'ink',
  'azur',
]

const POP_MIN_WIDTH = 210
/** Past the sidebar's expand transition (`--dur-slow`), plus a frame. */
const PLACE_FALLBACK_MS = 320
/** Long enough for an instant expand to lay out. */
const STILL_PLACE_MS = 32

export function WorkspacePill({ state, onOpenChange }: WorkspacePillProps) {
  const [open, setOpen] = useState(false)
  const [popEl, setPopEl] = useState<HTMLDivElement | null>(null)
  const anchorRef = useRef<HTMLButtonElement | null>(null)
  const [style, setStyle] = useState<CSSProperties>({})
  const [placed, setPlaced] = useState(false)
  const { pendingRenameWorkspaceId, clearRename } = usePendingRename()

  const active = state.workspaces.find((w) => w.id === state.active_workspace_id)
  const activePrivate = isPrivate(state, state.active_workspace_id)

  useEffect(() => {
    onOpenChange?.(open)
  }, [open, onOpenChange])

  // Cmd+N (and any other "rename this workspace" trigger) sets a pending
  // rename in context. Open the popover so the rename input is visible.
  useEffect(() => {
    if (pendingRenameWorkspaceId && !open) setOpen(true)
  }, [pendingRenameWorkspaceId, open])

  // Drop the pending rename when the popover closes by any path.
  useEffect(() => {
    if (!open && pendingRenameWorkspaceId) clearRename()
  }, [open, pendingRenameWorkspaceId, clearRename])

  useLayoutEffect(() => {
    if (!open) {
      setPlaced(false)
      return
    }

    const initialSidebar = anchorRef.current?.closest('.kb-side') as HTMLElement | null
    const startsCollapsed = !!initialSidebar && !initialSidebar.classList.contains('is-expanded')
    const place = () => {
      const anchor = anchorRef.current
      if (!anchor) return

      const rect = anchor.getBoundingClientRect()
      const sidebar = anchor.closest('.kb-side') as HTMLElement | null
      const bounds = sidebar?.getBoundingClientRect()
      const margin = 8
      const innerLeft = (bounds?.left ?? 0) + margin
      const innerRight = (bounds?.right ?? window.innerWidth) - margin
      const maxWidth = Math.max(POP_MIN_WIDTH, innerRight - innerLeft)
      const width = Math.min(POP_MIN_WIDTH, maxWidth)
      const left = Math.max(innerLeft, Math.min(rect.left, innerRight - width))

      setStyle({
        top: rect.bottom + 6,
        left,
        width,
      })
    }
    place()

    if (!startsCollapsed) setPlaced(true)
    const settle = () => {
      place()
      setPlaced(true)
    }
    const fallback = startsCollapsed
      ? window.setTimeout(settle, motionStill() ? STILL_PLACE_MS : PLACE_FALLBACK_MS)
      : 0
    window.addEventListener('resize', place)
    window.addEventListener('scroll', place, true)

    const anchor = anchorRef.current
    const sidebar = anchor?.closest('.kb-side') as HTMLElement | null
    const observer = anchor ? new ResizeObserver(place) : null
    if (anchor && observer) observer.observe(anchor)
    const onTransitionEnd = (e: TransitionEvent) => {
      place()
      if (e.propertyName === 'width') setPlaced(true)
    }
    if (sidebar) {
      sidebar.addEventListener('transitionrun', place)
      sidebar.addEventListener('transitionend', onTransitionEnd)
    }
    return () => {
      window.clearTimeout(fallback)
      window.removeEventListener('resize', place)
      window.removeEventListener('scroll', place, true)
      observer?.disconnect()
      if (sidebar) {
        sidebar.removeEventListener('transitionrun', place)
        sidebar.removeEventListener('transitionend', onTransitionEnd)
      }
    }
  }, [open])

  useEffect(() => {
    if (!open) return
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node | null
      if (!t) return
      if (popEl?.contains(t)) return
      if (anchorRef.current?.contains(t)) return
      setOpen(false)
    }
    document.addEventListener('mousedown', onDown)
    return () => document.removeEventListener('mousedown', onDown)
  }, [open, popEl])

  // Always-active dismiss listeners.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false)
    }
    const onCloseRequest = () => setOpen(false)
    document.addEventListener('keydown', onKey)
    window.addEventListener('wis-close-workspace-popover', onCloseRequest)
    return () => {
      document.removeEventListener('keydown', onKey)
      window.removeEventListener('wis-close-workspace-popover', onCloseRequest)
    }
  }, [])

  useEffect(() => {
    if (!open) return
    void commands.focusSelf().catch(() => undefined)
  }, [open])

  return (
    <div className="kb-ws-pill-wrap">
      <button
        ref={anchorRef}
        type="button"
        className={cx('kb-ws-pill', { 'is-private': activePrivate })}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {activePrivate ? (
          <span className="kb-ws-private-badge" aria-hidden="true">
            <WisMark variant="solid-closed" size={16} />
          </span>
        ) : (
          <span
            className={cx('kb-ws-dot', `accent-${active?.accent ?? 'primary'}`, {
              'has-icon': !!active?.icon,
            })}
            style={
              active?.custom_accent
                ? active.icon
                  ? { color: active.custom_accent }
                  : { background: active.custom_accent }
                : undefined
            }
          >
            {renderIconRef(active?.icon, 13)}
          </span>
        )}
        <span className="kb-ws-name">{active?.name ?? 'Workspace'}</span>
      </button>
      {open &&
        createPortal(
          <WorkspacePopover
            popRef={setPopEl}
            style={{ ...style, visibility: placed ? 'visible' : 'hidden' }}
            placed={placed}
            workspaces={state.workspaces}
            privateIds={
              new Set(state.workspaces.filter((w) => isPrivate(state, w.id)).map((w) => w.id))
            }
            containers={linkableContainers(state)}
            palette={state.settings.custom_accent_palette}
            activeId={state.active_workspace_id}
            onPick={() => setOpen(false)}
            initialEditingId={pendingRenameWorkspaceId}
            onEditingFinished={clearRename}
          />,
          document.body,
        )}
    </div>
  )
}

const NEW_CONTAINER = 'new'

interface WorkspacePopoverProps {
  workspaces: Workspace[]
  privateIds: ReadonlySet<WorkspaceId>
  containers: Container[]
  /** Position resolved; the enter animation waits for this. */
  placed: boolean
  /** Saved custom colours shared across workspaces. */
  palette: string[]
  activeId: WorkspaceId
  onPick: () => void
  popRef: (el: HTMLDivElement | null) => void
  style: CSSProperties
  /** Workspace id to mount in rename mode, e.g. just-created via Cmd+N. */
  initialEditingId?: WorkspaceId | null
  /** Called when rename mode exits (commit, cancel, or row change). */
  onEditingFinished?: () => void
}

function WorkspacePopover({
  workspaces,
  privateIds,
  containers,
  placed,
  palette,
  activeId,
  onPick,
  popRef,
  style,
  initialEditingId,
  onEditingFinished,
}: WorkspacePopoverProps) {
  const qc = useQueryClient()
  useEffect(() => {
    void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
  }, [qc])
  const [editingId, setEditingId] = useState<WorkspaceId | null>(initialEditingId ?? null)
  const [recoloringId, setRecoloringId] = useState<WorkspaceId | null>(null)
  const [confirmingDeleteId, setConfirmingDeleteId] = useState<WorkspaceId | null>(null)
  const [ticked, setTicked] = useState<ContainerId | null>(null)

  const create = useMutation({
    mutationFn: () => commands.createWorkspace('New workspace', 'primary'),
    onSuccess: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const createPrivate = useMutation({
    mutationFn: async () => {
      const ws = await commands.createPrivateWorkspace('Private', 'ink')
      await commands.setActiveWorkspace(ws.id)
      return ws
    },
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      onPick()
    },
  })

  const switchTo = useMutation({
    mutationFn: (id: WorkspaceId) => commands.setActiveWorkspace(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const rename = useMutation({
    mutationFn: ({ id, name }: { id: WorkspaceId; name: string }) =>
      commands.renameWorkspace(id, name),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setEditingId(null)
      onEditingFinished?.()
    },
  })

  const recolor = useMutation({
    mutationFn: ({ id, accent }: { id: WorkspaceId; accent: AccentColor }) =>
      commands.recolorWorkspace(id, accent),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setRecoloringId(null)
    },
  })

  const remove = useMutation({
    mutationFn: ({ id, container }: { id: WorkspaceId; container: ContainerId | null }) =>
      commands.deleteWorkspace(id, container),
    onError: (error) => showToast(errorMessage(error)),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })
      setConfirmingDeleteId(null)
    },
  })

  const customAccent = useMutation({
    mutationFn: ({ id, hex }: { id: WorkspaceId; hex: string }) =>
      commands.setWorkspaceCustomAccent(id, hex),
    onSuccess: () => void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const setIcon = useMutation({
    mutationFn: ({ id, icon }: { id: WorkspaceId; icon: string | null }) =>
      commands.setWorkspaceIcon(id, icon),
    onSuccess: () => void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const link = useMutation({
    mutationFn: ({ id, container }: { id: WorkspaceId; container: ContainerId | null }) =>
      container
        ? commands.setWorkspaceContainer(id, container)
        : commands.createWorkspaceContainer(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  // Saving a new colour appends it to the shared palette and applies it.
  const addCustom = useMutation({
    mutationFn: async ({ id, hex }: { id: WorkspaceId; hex: string }) => {
      if (!palette.includes(hex)) {
        await commands.updateSettings({ custom_accent_palette: [...palette, hex] })
      }
      return commands.setWorkspaceCustomAccent(id, hex)
    },
    onSuccess: () => void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
  })

  const confirmingWorkspace = workspaces.find((w) => w.id === confirmingDeleteId)
  const deletable = containerOnlyFor({ workspaces, containers }, confirmingDeleteId)

  return (
    <div
      ref={popRef}
      className={cx('kb-ws-pop', { 'is-in': placed })}
      role="dialog"
      aria-label="Workspaces"
      style={style}
    >
      <div className="kb-ws-pop-head">
        <span className="kb-ws-pop-title">Workspaces</span>
        <div className="kb-ws-pop-actions">
          <button
            type="button"
            className="kb-ws-pop-add is-private"
            aria-label="New private workspace"
            title="New private workspace"
            onClick={() => createPrivate.mutate()}
            disabled={createPrivate.isPending}
          >
            <WisMark variant="solid-closed" size={15} />
          </button>
          <button
            type="button"
            className="kb-ws-pop-add"
            aria-label="New workspace"
            onClick={() => create.mutate()}
            disabled={create.isPending}
          >
            <PlusIcon />
          </button>
        </div>
      </div>
      <ul className="kb-ws-list">
        {workspaces.map((w) => (
          <WorkspaceRow
            key={w.id}
            ws={w}
            privateRow={privateIds.has(w.id)}
            isActive={w.id === activeId}
            isEditing={editingId === w.id}
            isRecoloring={recoloringId === w.id}
            canDelete={workspaces.length > 1}
            onPick={() => {
              switchTo.mutate(w.id)
              onPick()
            }}
            onRenameStart={() => setEditingId(w.id)}
            onRenameSubmit={(name) => rename.mutate({ id: w.id, name })}
            onRecolorToggle={() =>
              setRecoloringId((prev) => (prev === w.id ? null : w.id))
            }
            onRecolor={(accent) => recolor.mutate({ id: w.id, accent })}
            onCustomAccent={(hex) => customAccent.mutate({ id: w.id, hex })}
            onIcon={(icon) => setIcon.mutate({ id: w.id, icon })}
            containers={containers}
            linking={link.isPending}
            onContainer={(container) => link.mutate({ id: w.id, container })}
            onAddCustom={(hex) => addCustom.mutate({ id: w.id, hex })}
            palette={palette}
            onDeleteRequest={() => {
              setConfirmingDeleteId(w.id)
              setTicked(null)
            }}
          />
        ))}
      </ul>

      {confirmingWorkspace && (
        <div className="kb-ws-confirm" role="alertdialog" aria-label="Confirm delete">
          <p className="kb-ws-confirm-msg">
            Delete <strong>{confirmingWorkspace.name}</strong>? Its tabs will be lost.
          </p>
          {deletable && (
            <label className="kb-ws-confirm-check">
              <input
                type="checkbox"
                checked={ticked === deletable.id}
                onChange={(e) => setTicked(e.target.checked ? deletable.id : null)}
              />
              <span>Also delete its container “{deletable.name}” and its site data</span>
            </label>
          )}
          <div className="kb-ws-confirm-actions">
            <button type="button" onClick={() => setConfirmingDeleteId(null)}>
              Cancel
            </button>
            <button
              type="button"
              className="danger"
              onClick={() =>
                remove.mutate({
                  id: confirmingWorkspace.id,
                  container: ticked !== null && ticked === deletable?.id ? ticked : null,
                })
              }
              disabled={remove.isPending}
            >
              Delete
            </button>
          </div>
        </div>
      )}
    </div>
  )
}

interface WorkspaceRowProps {
  ws: Workspace
  privateRow: boolean
  isActive: boolean
  isEditing: boolean
  isRecoloring: boolean
  canDelete: boolean
  onPick: () => void
  onRenameStart: () => void
  onRenameSubmit: (name: string) => void
  onRecolorToggle: () => void
  onRecolor: (accent: AccentColor) => void
  onCustomAccent: (hex: string) => void
  onIcon: (icon: string | null) => void
  containers: Container[]
  linking: boolean
  /** `null` asks for a new container. */
  onContainer: (container: ContainerId | null) => void
  onAddCustom: (hex: string) => void
  palette: string[]
  onDeleteRequest: () => void
}

function WorkspaceRow({
  ws,
  privateRow,
  isActive,
  isEditing,
  isRecoloring,
  canDelete,
  onPick,
  onRenameStart,
  onRenameSubmit,
  onRecolorToggle,
  onRecolor,
  onCustomAccent,
  onIcon,
  containers,
  linking,
  onContainer,
  onAddCustom,
  palette,
  onDeleteRequest,
}: WorkspaceRowProps) {
  const [draft, setDraft] = useState(ws.name)
  const [pendingColor, setPendingColor] = useState<string | null>(null)
  const inputRef = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    if (isEditing) {
      setDraft(ws.name)
      requestAnimationFrame(() => inputRef.current?.select())
    }
  }, [isEditing, ws.name])

  const submitName = () => {
    const trimmed = draft.trim()
    if (trimmed && trimmed !== ws.name) onRenameSubmit(trimmed)
    else onRenameSubmit(ws.name)
  }

  return (
    <li className={cx('kb-ws-row', { active: isActive, 'is-private': privateRow })}>
      <div className="kb-ws-row-main">
        {privateRow ? (
          <span className="kb-ws-row-private" role="img" aria-label="Private workspace" title="Private workspace">
            <WisMark variant="solid-closed" size={15} />
          </span>
        ) : (
          <button
            type="button"
            className={cx('kb-ws-dot-btn', `accent-${ws.accent}`, {
              active: isRecoloring,
              'has-icon': !!ws.icon,
            })}
            style={
              ws.custom_accent
                ? ws.icon
                  ? { color: ws.custom_accent }
                  : { background: ws.custom_accent }
                : undefined
            }
            aria-label={`Recolor ${ws.name}`}
            onClick={(e) => {
              e.stopPropagation()
              onRecolorToggle()
            }}
          >
            {renderIconRef(ws.icon, 13)}
          </button>
        )}
        {isEditing ? (
          <input
            ref={inputRef}
            className="kb-ws-row-input"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={submitName}
            onKeyDown={(e) => {
              if (e.key !== 'Enter' && e.key !== 'Escape') return
              const row = e.currentTarget.closest<HTMLElement>('.kb-ws-row')
              if (e.key === 'Enter') submitName()
              else onRenameSubmit(ws.name)
              requestAnimationFrame(() => row?.querySelector<HTMLElement>('.kb-ws-row-name')?.focus())
            }}
            onClick={(e) => e.stopPropagation()}
          />
        ) : (
          <span
            className="kb-ws-row-name"
            role="button"
            tabIndex={0}
            aria-current={isActive ? 'true' : undefined}
            aria-keyshortcuts="F2"
            title="Right-click or press F2 to rename"
            onClick={onPick}
            onContextMenu={(e) => {
              e.preventDefault()
              e.stopPropagation()
              onRenameStart()
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onPick()
              else if (e.key === 'F2') onRenameStart()
            }}
          >
            {ws.name}
          </span>
        )}
      </div>
      <button
        type="button"
        className="kb-ws-row-delete"
        aria-label={canDelete ? `Delete ${ws.name}` : 'Cannot delete the only workspace'}
        disabled={!canDelete}
        onClick={(e) => {
          e.stopPropagation()
          if (canDelete) onDeleteRequest()
        }}
      >
        <XIcon />
      </button>
      {isRecoloring && (
        <div className="kb-ws-editpop" role="group" aria-label="Customize workspace">
        <div className="kb-ws-swatches">
          {ACCENTS.map((accent) => (
            <button
              key={accent}
              type="button"
              className={cx('kb-ws-swatch', `accent-${accent}`, {
                on: !ws.custom_accent && accent === ws.accent,
              })}
              aria-label={accentName(accent)}
              aria-pressed={!ws.custom_accent && accent === ws.accent}
              onClick={(e) => {
                e.stopPropagation()
                onRecolor(accent)
              }}
            />
          ))}
          {palette.map((color) => (
            <button
              key={color}
              type="button"
              className={cx('kb-ws-swatch', { on: ws.custom_accent === color })}
              style={{ background: color }}
              aria-label={`Use ${color}`}
              title={color}
              onClick={(e) => {
                e.stopPropagation()
                onCustomAccent(color)
              }}
            />
          ))}
          {pendingColor === null ? (
            <button
              type="button"
              className="kb-ws-swatch is-add"
              aria-label="Add custom colour"
              title="Add custom colour"
              onClick={(e) => {
                e.stopPropagation()
                setPendingColor('#7c83ff')
              }}
            >
              <PlusIcon />
            </button>
          ) : (
            <span
              className="kb-ws-swatch is-pending"
              onClick={(e) => e.stopPropagation()}
              role="presentation"
            >
              <ColorPicker
                value={pendingColor}
                onChange={setPendingColor}
                label="New workspace colour"
                autoOpen
                onConfirm={() => {
                  onAddCustom(pendingColor)
                  setPendingColor(null)
                }}
                onCancel={() => setPendingColor(null)}
              />
            </span>
          )}
        </div>
        {!privateRow && <IconPicker value={ws.icon} onPick={onIcon} />}
        {!privateRow && (
          <label className="kb-ws-container" onClick={(e) => e.stopPropagation()}>
            <span className="kb-ws-container-label">Container</span>
            <span className="kb-select">
              <select
                value={ws.container_id}
                disabled={linking}
                onChange={(e) => {
                  const value = e.currentTarget.value
                  onContainer(value === NEW_CONTAINER ? null : (value as ContainerId))
                }}
              >
                {containers.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
                <option value={NEW_CONTAINER}>New container</option>
              </select>
            </span>
          </label>
        )}
        </div>
      )}
    </li>
  )
}
