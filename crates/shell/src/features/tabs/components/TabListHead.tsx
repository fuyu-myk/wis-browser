import { useMutation, useQueryClient } from '@tanstack/react-query'

import { commands } from '@/bindings/commands'
import type { BrowserState, WorkspaceId } from '@/bindings/types'
import { FOLDER_ACCENTS } from '@/lib/accents'
import { FolderPlusIcon, PlusIcon } from '@/lib/icons'
import { resolveNewTabUrl } from '@/lib/url'
import { BROWSER_STATE_KEY } from '@/hooks/useBrowserState'

interface TabListHeadProps {
  workspaceId: WorkspaceId | null
  folderCount: number
}

/** New tab and New folder, held above the sidebar's scrolling tab list. */
export function TabListHead({ workspaceId, folderCount }: TabListHeadProps) {
  const qc = useQueryClient()
  const invalidate = () => qc.invalidateQueries({ queryKey: BROWSER_STATE_KEY })

  const createTab = useMutation({
    // The explicit "+ New tab" button always makes a loose, top-level tab; only
    // Cmd+T and link/bookmark opens honour the selected folder. Read settings
    // from the cache at click time so the button honours the new-tab target
    // (homepage vs launchpad) without subscribing the strip to re-renders.
    mutationFn: (id: WorkspaceId) => {
      const settings = qc.getQueryData<BrowserState>([...BROWSER_STATE_KEY])?.settings
      return commands.createLooseTab(id, resolveNewTabUrl(settings))
    },
    onSuccess: invalidate,
  })
  const createFolder = useMutation({
    mutationFn: (id: WorkspaceId) =>
      commands.createTabFolder(
        id,
        'New folder',
        FOLDER_ACCENTS[folderCount % FOLDER_ACCENTS.length],
      ),
    onSuccess: invalidate,
  })

  return (
    <div className="kb-tabs-head">
      <button
        type="button"
        className="kb-newtab-row"
        onClick={() => workspaceId && createTab.mutate(workspaceId)}
        disabled={!workspaceId || createTab.isPending}
      >
        <PlusIcon />
        <span>New tab</span>
      </button>
      <button
        type="button"
        className="kb-newfolder-row"
        onClick={() => workspaceId && createFolder.mutate(workspaceId)}
        disabled={!workspaceId || createFolder.isPending}
      >
        <FolderPlusIcon />
        <span>New folder</span>
      </button>
    </div>
  )
}
