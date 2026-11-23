import type { UserSettings } from '@/bindings/types'

export type SidebarMode = 'fixed' | 'floating' | 'hidden'

export function sidebarMode(settings: Pick<UserSettings, 'sidebar_collapsible' | 'focus_mode'>): SidebarMode {
  if (settings.focus_mode) return 'hidden'
  return settings.sidebar_collapsible ? 'floating' : 'fixed'
}
