import { type ReactElement, type ReactNode, useLayoutEffect, useRef, useState } from 'react'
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
  // Non-touch lists always keep the same windowed structure: crossing a count
  // threshold must not swap the subtree, because swapping unmounts the focused
  // row even when its model is unchanged. Small counts mount every row anyway.
  if (props.touch) {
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
        .map((i) => {
          const node = row(i)
          // Key by the row's model identity, never its position: a refresh that
          // reorders the catalog moves the wrapper with its model, so the focused
          // button stays mounted instead of being replaced at its old position.
          const key = (node as ReactElement | null)?.key ?? i
          return (
            <div
              key={key}
              className="absolute inset-x-0"
              style={{ top: `${(i * HEIGHT) / 16}rem` }}
              onFocusCapture={() => setFocused(i)}
            >
              {node}
            </div>
          )
        })}
    </div>
  )
}
