import type { Container, Workspace } from '@/bindings/types'
import { containerPointer, openContainer } from '@/features/workspaces/lib/containers'

interface ContainerPointerProps {
  container: Container
  /** The other workspaces linked to it. */
  sharing: ReadonlyArray<Workspace>
  aspect: 'protection' | 'network'
}

/** 
 * A Settings row naming the current workspace's container, with a way to
 * its row in Settings > Containers.
 */
export function ContainerPointer({ container, sharing, aspect }: ContainerPointerProps) {
  return (
    <div className="row">
      <div className="l">
        <span>This workspace’s container</span>
        <span>{containerPointer(container, sharing, aspect)}</span>
      </div>
      <button
        type="button"
        className="kb-btn"
        aria-label={`Edit the ${container.name} container`}
        onClick={() => openContainer(container.id)}
      >
        Edit
      </button>
    </div>
  )
}
