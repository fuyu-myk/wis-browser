/**
 * Single source of truth for user-invokable features that are not available on
 * a given platform, so an invocation can raise a "{feature} not available on
 * {target}" toast instead of silently no-op'ing or surfacing a raw error.
 *
 * The lists reflect the *current* build: a feature that has a working native
 * implementation on a platform must not appear here for that platform. Keep
 * this in lockstep with the Rust cfg-gated command arms: a feature wired up on
 * Windows/Linux should be removed from its entry here.
 */

import { currentPlatform, type Platform } from '@/lib/platform'
import { showToast } from '@/lib/toast'

/** Exact platform names for the toast message. */
export const PLATFORM_LABEL: Record<Platform, string> = {
  macos: 'macOS',
  windows: 'Windows',
  linux: 'Linux',
}

interface FeatureSupport {
  /** The exact feature name shown in the toast. */
  label: string
  /** Platforms the feature is not available on. */
  unavailableOn: readonly Platform[]
}

/**
 * Keyed by a stable feature id. For features driven by a `KeyAction` the id is
 * the action id.
 */
const FEATURES: Readonly<Record<string, FeatureSupport>> = {
  // macOS reparents the webview into a floating window; Windows uses the
  // engine's native Picture-in-Picture. Linux (WebKitGTK) has neither yet.
  pop_out_video: { label: 'Video pop-out', unavailableOn: ['linux'] },
  // The provider key is sealed in the OS key store (Keychain / DPAPI), and
  // Linux has none, so only a server that needs no key works there. Mirrors
  // `key_store()` in `ai/chat.rs`.
  ai_api_key: { label: 'API key storage', unavailableOn: ['linux'] },
  // The `wisCanvas` page channel is macOS only so far.
  canvases: { label: 'Canvases', unavailableOn: [] },
  // Set per page through WebKit's navigation preferences.
  site_javascript: { label: 'JavaScript switch', unavailableOn: ['windows', 'linux'] },
  site_fingerprinting: { label: 'Fingerprinting protection switch', unavailableOn: ['windows', 'linux'] },
  // WebKit reports what its rule lists and the page's failed loads blocked.
  site_block_counts: { label: 'Blocked counts', unavailableOn: ['windows', 'linux'] },
  // WebKit's Lockdown Mode, set when a webview is created.
  lockdown_mode: { label: 'Lockdown Mode', unavailableOn: ['windows', 'linux'] },
  // Listing and clearing a store by site.
  site_data: { label: 'Site data', unavailableOn: ['linux'] },
  // Apple's Translation framework, through the Swift bridge.
  toggle_translation: { label: 'Translation', unavailableOn: ['windows', 'linux'] },
}

/** True when `featureId` is not available on the running platform. */
export function isFeatureUnavailableHere(featureId: string): boolean {
  const feature = FEATURES[featureId]
  return feature ? feature.unavailableOn.includes(currentPlatform()) : false
}

/**
 * If `featureId` is unavailable on the running platform, show the
 * "{feature} not available on {target}" toast and return `true`. 
 * Returns `false` (and shows nothing) otherwise, including for unknown ids.
 */
export function guardFeatureUnavailable(featureId: string): boolean {
  const feature = FEATURES[featureId]
  if (!feature || !feature.unavailableOn.includes(currentPlatform())) return false
  showToast(`${feature.label} not available on ${PLATFORM_LABEL[currentPlatform()]}`)
  return true
}
