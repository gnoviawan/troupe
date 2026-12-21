import { type ReactNode, useLayoutEffect, useRef, useState } from 'react'
import { AGENT_TRACK, spacingPx } from './selector-model'
import { PICKER_ROW } from './selector-tokens'

const HEIGHT = spacingPx(PICKER_ROW.height)
const VISIBLE = Math.ceil(AGENT_TRACK.listMaxHeight / HEIGHT)
const OVERSCAN = 4

interface ModelRowsProps {
  count: number
  selected: number
  row: (index: number) => ReactNode
}

export function ModelRows(props: ModelRowsProps & { touch: boolean }): ReactNode {
  if (props.touch || props.count <= VISIBLE * 2) {
    return Array.from({ length: props.count }, (_, i) => props.row(i))
  }
  return <WindowedRows {...props} />
}

function WindowedRows({ count, selected, row }: ModelRowsProps): ReactNode {
  const ref = useRef<HTMLDivElement>(null)
  const [start, setStart] = useState(0)
  const [focused, setFocused] = useState(-1)

  useLayoutEffect(() => {
    const rows = ref.current
    const list = rows?.parentElement
    if (!rows || !list) return
    const update = (): void => {
      const height = rows.offsetHeight / count || HEIGHT
      setStart(Math.max(0, Math.floor((list.scrollTop - rows.offsetTop) / height)))
    }
    update()
    list.addEventListener('scroll', update)
    const observer = new ResizeObserver(update)
    observer.observe(rows)
    for (const child of list.children) {
      if (child === rows) break
      observer.observe(child)
    }
    return () => {
      list.removeEventListener('scroll', update)
      observer.disconnect()
    }
  }, [count])

  // Home, End and Arrow keys move between mounted buttons. Keep their targets
  // and the selected row (Edit and scrollIntoView) available outside the viewport.
  const indexes = new Set([0, count - 1, selected, focused - 1, focused, focused + 1])
  for (let i = start - OVERSCAN; i < start + VISIBLE + OVERSCAN; i++) indexes.add(i)
  return (
    <div ref={ref} className="relative" style={{ height: `${(count * HEIGHT) / 16}rem` }}>
      {[...indexes]
        .filter((i) => i >= 0 && i < count)
        .sort((a, b) => a - b)
        .map((i) => (
          <div
            key={i}
            className="absolute inset-x-0"
            style={{ top: `${(i * HEIGHT) / 16}rem` }}
            onFocusCapture={() => setFocused(i)}
          >
            {row(i)}
          </div>
        ))}
    </div>
  )
}
