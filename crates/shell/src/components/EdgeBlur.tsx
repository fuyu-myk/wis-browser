interface EdgeBlurProps {
  edge: 'start' | 'end'
}

/** A gradient blur for one end of a scroller marked by useScrollEdges. */
export function EdgeBlur({ edge }: EdgeBlurProps) {
  return (
    <div className={`kb-edge-blur is-${edge}`} aria-hidden>
      <i />
      <i />
      <i />
      <i />
    </div>
  )
}
