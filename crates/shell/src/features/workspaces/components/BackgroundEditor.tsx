/**
 * Per-workspace background editor, hosted on the settings page (Appearance).
 * Edits apply live (debounced through the coalesced persistence path) and
 * "Theme default" clears the override.
 */

import { lazy, Suspense, useEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type {
  Background,
  GradientSpec,
  ImageBackground,
  SceneBackground,
  Workspace,
  WorkspaceId,
} from '@/bindings/types'
import { SCENE_LIST, sceneById } from '@/features/scenes/lib/catalogue'
import { SceneFiles } from '@/features/scenes/components/SceneFiles'
import { ScenePicker } from '@/features/scenes/components/ScenePicker'
import { useSceneFiles } from '@/features/scenes/hooks/useSceneFiles'
import { pendingApply } from '@/features/workspaces/lib/pendingApply'
import {
  backgroundCss, defaultGradient, fitCss, gradientCss, withSceneOption,
} from '@/features/workspaces/lib/background'
import { PlusIcon, XIcon } from '@/lib/icons'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'
import { errorMessage } from '@/lib/errors'
import { showToast } from '@/lib/toast'
import { ColorPicker, Segmented } from '@/components/controls'

const APPLY_DEBOUNCE_MS = 150
const MAX_STOPS = 8
const MAX_ANGLE = 180
const MAX_DIM = 80
const MAX_BLUR = 40

const ScenePreview = lazy(() => import('@/features/scenes/components/ScenePreview'))
const OPEN_METEO = 'https://open-meteo.com/'
const CC_BY = 'https://creativecommons.org/licenses/by/4.0/'

const MODE_OPTIONS = [
  { value: 'theme' as const, label: 'Theme' },
  { value: 'gradient' as const, label: 'Gradient' },
  { value: 'image' as const, label: 'Image' },
  { value: 'scene' as const, label: 'Scene' },
]
type Mode = (typeof MODE_OPTIONS)[number]['value']

interface BackgroundEditorProps {
  ws: Workspace
}

export function BackgroundEditor({ ws }: BackgroundEditorProps) {
  const qc = useQueryClient()
  const openTab = (e: ReactMouseEvent<HTMLAnchorElement>, url: string) => {
    e.preventDefault()
    commands.createTab(ws.id, url).catch((err: unknown) => {
      // eslint-disable-next-line no-console
      console.warn('open link', err)
    })
  }
  const stored =
    ws.background && 'gradient' in ws.background
      ? ws.background.gradient
      : (ws.background_drafts?.gradient ?? null)
  const storedImage =
    ws.background && 'image' in ws.background
      ? ws.background.image
      : (ws.background_drafts?.image ?? null)
  const storedScene =
    ws.background && 'scene' in ws.background
      ? ws.background.scene
      : (ws.background_drafts?.scene ?? null)
  const [draft, setDraft] = useState<GradientSpec | null>(stored)
  const [imageDraft, setImageDraft] = useState<ImageBackground | null>(storedImage)
  const [sceneDraft, setSceneDraft] = useState<SceneBackground | null>(storedScene)
  // Explicit mode: the inactive variants' drafts are kept around so toggling
  // Theme -> Gradient -> Image and back restores what the user configured.
  const activeMode: Mode = !ws.background
    ? 'theme'
    : 'gradient' in ws.background
      ? 'gradient'
      : 'image' in ws.background
        ? 'image'
        : 'scene'
  const [mode, setModeState] = useState<Mode>(activeMode)
  const sceneFiles = useSceneFiles()
  /** The latest scene draft, for a file added after edits made while it was being checked. */
  const sceneRef = useRef(sceneDraft)
  sceneRef.current = sceneDraft

  // Editing follows the selected workspace.
  const wsId = ws.id
  const wsIdRef = useRef(wsId)
  wsIdRef.current = wsId
  useEffect(() => {
    setDraft(stored)
    setImageDraft(storedImage)
    setSceneDraft(storedScene)
    setModeState(activeMode)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wsId])

  const apply = useMutation({
    mutationFn: ({ id, bg }: { id: WorkspaceId; bg: Background | null }) =>
      commands.setWorkspaceBackground(id, bg),
    onSuccess: () => void qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY }),
    onError: (error) => showToast(errorMessage(error)),
  })

  // Debounce slider/picker bursts into one command.
  const [pending] = useState(() =>
    pendingApply<WorkspaceId, Background>((id, bg) => apply.mutate({ id, bg }), APPLY_DEBOUNCE_MS),
  )
  useEffect(() => () => pending.flush(), [pending])

  const update = (next: GradientSpec) => {
    setDraft(next)
    pending.schedule(ws.id, { gradient: next })
  }

  const updateImage = (next: ImageBackground) => {
    setImageDraft(next)
    pending.schedule(ws.id, { image: next })
  }

  const updateScene = (next: SceneBackground) => {
    setSceneDraft(next)
    pending.schedule(ws.id, { scene: next })
  }

  // Switch to theme default, keeping the gradient/image drafts so the
  // other modes restore the user's configuration when reselected.
  const reset = () => {
    setModeState('theme')
    pending.cancel()
    apply.mutate({ id: ws.id, bg: null })
  }

  const chooseImage = async () => {
    const id = ws.id
    const asset = await commands.importWallpaper().catch(() => null)
    if (!asset) return
    const next: ImageBackground = {
      asset,
      fit: imageDraft?.fit ?? 'cover',
      dim: imageDraft?.dim ?? 0,
      blur: imageDraft?.blur ?? 0,
    }
    apply.mutate({ id, bg: { image: next } })
    if (wsIdRef.current !== id) return
    setImageDraft(next)
    setModeState('image')
  }

  const setMode = (next: Mode) => {
    if (next === mode) return
    // A waiting edit would race the new mode's apply below; the image picker waits on the user.
    if (next === 'image' && !imageDraft) pending.flush()
    else pending.cancel()
    if (next === 'theme') {
      reset()
    } else if (next === 'gradient') {
      const dark = document.body.getAttribute('data-mode') === 'dark'
      const seed = draft ?? stored ?? defaultGradient(dark)
      setDraft(seed)
      setModeState('gradient')
      apply.mutate({ id: ws.id, bg: { gradient: seed } })
    } else if (next === 'scene') {
      const seed = sceneDraft ?? { scene: SCENE_LIST[0].id, dim: 0 }
      setSceneDraft(seed)
      setModeState('scene')
      apply.mutate({ id: ws.id, bg: { scene: seed } })
    } else if (imageDraft) {
      setModeState('image')
      apply.mutate({ id: ws.id, bg: { image: imageDraft } })
    } else {
      // Image mode needs an asset; the current background stays until one
      // is chosen, so cancelling the picker changes nothing.
      void chooseImage()
    }
  }

  const modeSelector = (
    <Segmented
      value={mode}
      onChange={setMode}
      options={MODE_OPTIONS}
      ariaLabel="Background type"
    />
  )

  if (mode === 'scene' && sceneDraft) {
    const backdrop = backgroundCss({ scene: sceneDraft }) ?? undefined
    const picked = sceneDraft.options?.[sceneDraft.scene]
    return (
      <div className="kb-ws-bg">
        {modeSelector}
        <Suspense fallback={<div className="kb-ws-bg-preview is-scene" style={{ background: backdrop }} />}>
          <ScenePreview sceneId={sceneDraft.scene} dim={sceneDraft.dim} options={picked} backdrop={backdrop} />
        </Suspense>
        <SceneFiles
          key={ws.id}
          selected={sceneDraft.scene}
          files={sceneFiles}
          onAdded={(scene) => {
            if (sceneRef.current) updateScene({ ...sceneRef.current, scene })
          }}
          onRemoving={() => {
            pending.cancel()
          }}
          onRemoved={() => {
            setSceneDraft((d) => d && { ...d, scene: SCENE_LIST[0].id })
            setModeState('theme')
          }}
        >
          <ScenePicker
            value={sceneDraft.scene}
            files={sceneFiles}
            onChange={(scene) => updateScene({ ...sceneDraft, scene })}
          />
        </SceneFiles>
        {sceneById(sceneDraft.scene)?.options?.map((option) => (
          <div key={option.id} className="kb-ws-bg-option">
            <span>{option.label}</span>
            <Segmented
              value={option.choices.find((c) => c.id === picked?.[option.id])?.id ?? option.choices[0].id}
              onChange={(choice) => updateScene(withSceneOption(sceneDraft, option, choice))}
              options={option.choices.map((c) => ({ value: c.id, label: c.label }))}
              ariaLabel={option.label}
            />
          </div>
        ))}
        {sceneById(sceneDraft.scene)?.weather && picked?.weather !== 'seasonal' ? (
          <p className="kb-ws-bg-credit">
            Weather data by <a href={OPEN_METEO} onClick={(e) => openTab(e, OPEN_METEO)}>Open-Meteo.com</a> (
            <a href={CC_BY} onClick={(e) => openTab(e, CC_BY)}>CC BY 4.0</a>), asked only for the scene's own place.
            Open-Meteo sees your connection unless this workspace goes through Tor or a proxy.
          </p>
        ) : null}
        <label className="kb-ws-bg-angle">
          <span>Dim</span>
          <input
            type="range"
            min={0}
            max={MAX_DIM}
            value={sceneDraft.dim}
            onChange={(e) => updateScene({ ...sceneDraft, dim: Number(e.target.value) })}
            aria-label="Scene dim"
          />
          <input
            type="number"
            className="kb-ws-bg-angle-num"
            min={0}
            max={MAX_DIM}
            value={sceneDraft.dim}
            onChange={(e) => {
              const dim = Math.min(MAX_DIM, Math.max(0, Math.round(Number(e.target.value))))
              if (Number.isFinite(dim)) updateScene({ ...sceneDraft, dim })
            }}
            aria-label="Scene dim percent"
          />
        </label>
      </div>
    )
  }

  if (mode === 'image' && imageDraft) {
    return (
      <div className="kb-ws-bg">
        {modeSelector}
        <div className="kb-ws-bg-preview is-image">
          <span
            className="kb-ws-bg-preview-img"
            style={{
              backgroundImage: `url("wis-asset://wallpaper/${imageDraft.asset}")`,
              backgroundSize: fitCss(imageDraft.fit).size,
              backgroundRepeat: fitCss(imageDraft.fit).repeat,
              filter: `blur(${Math.min(4, imageDraft.blur / 6)}px)`,
            }}
            aria-hidden
          />
          <span
            className="kb-ws-bg-preview-dim"
            style={{ background: `rgba(0, 0, 0, ${(imageDraft.dim / 100).toFixed(2)})` }}
            aria-hidden
          />
        </div>
        <div className="kb-ws-bg-actions">
          <button type="button" className="kb-ws-bg-add" onClick={() => void chooseImage()}>
            Choose image
          </button>
          <Segmented
            value={imageDraft.fit}
            onChange={(fit) => updateImage({ ...imageDraft, fit })}
            options={[
              { value: 'cover' as const, label: 'Cover' },
              { value: 'contain' as const, label: 'Contain' },
              { value: 'tile' as const, label: 'Tile' },
            ]}
            ariaLabel="Image fit"
          />
        </div>
        <label className="kb-ws-bg-angle">
          <span>Dim</span>
          <input
            type="range"
            min={0}
            max={MAX_DIM}
            value={imageDraft.dim}
            onChange={(e) => updateImage({ ...imageDraft, dim: Number(e.target.value) })}
            aria-label="Image dim"
          />
          <input
            type="number"
            className="kb-ws-bg-angle-num"
            min={0}
            max={MAX_DIM}
            value={imageDraft.dim}
            onChange={(e) => {
              const dim = Math.min(MAX_DIM, Math.max(0, Math.round(Number(e.target.value))))
              if (Number.isFinite(dim)) updateImage({ ...imageDraft, dim })
            }}
            aria-label="Image dim percent"
          />
        </label>
        <label className="kb-ws-bg-angle">
          <span>Blur</span>
          <input
            type="range"
            min={0}
            max={MAX_BLUR}
            value={imageDraft.blur}
            onChange={(e) => updateImage({ ...imageDraft, blur: Number(e.target.value) })}
            aria-label="Image blur"
          />
          <input
            type="number"
            className="kb-ws-bg-angle-num"
            min={0}
            max={MAX_BLUR}
            value={imageDraft.blur}
            onChange={(e) => {
              const blur = Math.min(MAX_BLUR, Math.max(0, Math.round(Number(e.target.value))))
              if (Number.isFinite(blur)) updateImage({ ...imageDraft, blur })
            }}
            aria-label="Image blur px"
          />
        </label>
      </div>
    )
  }

  if (mode !== 'gradient' || !draft) {
    return <div className="kb-ws-bg">{modeSelector}</div>
  }

  const setAngle = (raw: number) => {
    const angle = Math.min(MAX_ANGLE, Math.max(0, Math.round(raw)))
    if (Number.isFinite(angle)) update({ ...draft, angle })
  }
  const setStop = (index: number, patch: Partial<GradientSpec['stops'][number]>) => {
    const stops = draft.stops.map((s, i) => (i === index ? { ...s, ...patch } : s))
    update({ ...draft, stops })
  }
  // Positions stay ascending: each stop is clamped between its neighbours.
  const setStopPosition = (index: number, raw: number) => {
    if (!Number.isFinite(raw)) return
    const lo = index > 0 ? draft.stops[index - 1].position : 0
    const hi = index < draft.stops.length - 1 ? draft.stops[index + 1].position : 100
    setStop(index, { position: Math.min(hi, Math.max(lo, Math.round(raw))) })
  }
  const addStop = () => {
    if (draft.stops.length >= MAX_STOPS) return
    const last = draft.stops[draft.stops.length - 1]
    update({ ...draft, stops: [...draft.stops, { ...last, position: 100 }] })
  }
  const removeStop = (index: number) => {
    if (draft.stops.length <= 2) return
    update({ ...draft, stops: draft.stops.filter((_, i) => i !== index) })
  }

  return (
    <div className="kb-ws-bg">
      {modeSelector}
      <div className="kb-ws-bg-preview" style={{ background: gradientCss(draft) }} />
      <label className="kb-ws-bg-angle">
        <span>Angle</span>
        <input
          type="range"
          min={0}
          max={MAX_ANGLE}
          value={draft.angle}
          onChange={(e) => setAngle(Number(e.target.value))}
          aria-label="Gradient angle"
        />
        <input
          type="number"
          className="kb-ws-bg-angle-num"
          min={0}
          max={MAX_ANGLE}
          value={draft.angle}
          onChange={(e) => setAngle(Number(e.target.value))}
          aria-label="Gradient angle in degrees"
        />
      </label>
      <label className="kb-ws-bg-angle">
        <span>Opacity</span>
        <input
          type="range"
          min={0}
          max={100}
          value={draft.opacity}
          onChange={(e) => update({ ...draft, opacity: Number(e.target.value) })}
          aria-label="Gradient opacity"
        />
        <input
          type="number"
          className="kb-ws-bg-angle-num"
          min={0}
          max={100}
          value={draft.opacity}
          onChange={(e) => {
            const opacity = Math.min(100, Math.max(0, Math.round(Number(e.target.value))))
            if (Number.isFinite(opacity)) update({ ...draft, opacity })
          }}
          aria-label="Gradient opacity percent"
        />
      </label>
      <ul className="kb-ws-bg-stops">
        {draft.stops.map((stop, i) => (
          // Index keys are fine: stops are positional and the list is tiny.
          <li key={i} className="kb-ws-bg-stop">
            <ColorPicker
              value={stop.color}
              onChange={(color) => setStop(i, { color })}
              label={`Stop ${i + 1} colour`}
            />
            <input
              type="range"
              min={0}
              max={100}
              value={stop.position}
              onChange={(e) => setStopPosition(i, Number(e.target.value))}
              aria-label={`Stop ${i + 1} position`}
            />
            <input
              type="number"
              className="kb-ws-bg-angle-num"
              min={0}
              max={100}
              value={stop.position}
              onChange={(e) => setStopPosition(i, Number(e.target.value))}
              aria-label={`Stop ${i + 1} position percent`}
            />
            <button
              type="button"
              className="kb-ws-bg-del"
              aria-label="Remove stop"
              disabled={draft.stops.length <= 2}
              onClick={() => removeStop(i)}
            >
              <XIcon />
            </button>
          </li>
        ))}
      </ul>
      <div className="kb-ws-bg-actions">
        <button
          type="button"
          className="kb-ws-bg-add"
          onClick={addStop}
          disabled={draft.stops.length >= MAX_STOPS}
        >
          <PlusIcon /> Stop
        </button>
        <button type="button" className="kb-ws-bg-reset" onClick={reset}>
          Theme default
        </button>
      </div>
    </div>
  )
}
