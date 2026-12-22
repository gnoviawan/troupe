import { AnimatePresence, motion, useReducedMotion } from 'framer-motion'
import { useEffect, useRef, useState } from 'react'
import { Square } from '@/components/icons'
import { Spinner } from '@/components/ui/spinner'
import { cn } from '@/lib/utils'
import { EASE_IN_OUT, iconPop } from './chat-motion'

/**
 * `value`, changing at most once per `ms`. The first change after a quiet
 * spell shows at once; a change that follows too soon waits for the rest of
 * the window and then shows the newest value, so a fast stream of tool calls
 * does not make a line flicker.
 */
export function useThrottledValue<T>(value: T, ms: number): T {
  const [shown, setShown] = useState(value)
  const lastChange = useRef(0)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => {
    if (Object.is(value, shown)) return
    const wait = lastChange.current + ms - Date.now()
    const show = (): void => {
      timer.current = null
      lastChange.current = Date.now()
      setShown(value)
    }
    if (wait <= 0) {
      show()
      return
    }
    timer.current = setTimeout(show, wait)
    return () => {
      if (timer.current !== null) clearTimeout(timer.current)
      timer.current = null
    }
  }, [value, shown, ms])

  return shown
}
/** A detail line changes at most this often, so a fast run of tool calls does not flicker. */
const DETAIL_THROTTLE_MS = 500

/**
 * One row of the agents tray (Wonder "41 Agents Tray Expanded"): an open
 * button (avatar, title, detail, chip, elapsed) and, beside it, the Stop slot.
 * The slot keeps its 28px when nothing can stop, so every elapsed time lines up.
 */
export function TrayRow({
  attr,
  selected = false,
  haspopup,
  onOpen,
  avatar,
  title,
  muted = false,
  detail,
  chip,
  status,
  elapsed,
  stop
}: {
  /** The `data-*` attribute that names the row, with its id. */
  attr: { name: 'data-subagent-row' | 'data-background-command-row'; id: string }
  selected?: boolean
  haspopup?: 'dialog'
  onOpen: (event: React.MouseEvent<HTMLButtonElement>) => void
  avatar: React.ReactNode
  title: string
  /** Ended: the title steps back to the muted ink. */
  muted?: boolean
  detail: React.ReactNode
  chip?: React.ReactNode
  /** A command's "Running" / "Ended". */
  status?: string
  elapsed: React.ReactNode
  /** The Stop button, or nothing. */
  stop?: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      className={cn(
        '@container flex w-full min-w-0 items-center rounded-lg pr-1',
        selected ? 'bg-foreground/10' : 'hover:bg-foreground/[0.04]',
        // Hover fades in over 80ms; leaving is instant.
        'hover:transition-colors hover:duration-[80ms] hover:ease-[var(--ease-out)]'
      )}
    >
      <button
        type="button"
        {...{ [attr.name]: attr.id }}
        aria-haspopup={haspopup}
        aria-current={selected ? 'true' : undefined}
        onClick={onOpen}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg py-2 pl-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
      >
        {avatar}
        <span className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span
            className={cn(
              'min-w-0 truncate text-sm font-medium',
              muted ? 'text-muted-foreground' : 'text-foreground'
            )}
          >
            {title}
          </span>
          {detail}
        </span>
        {chip}
        {status && (
          <span className="shrink-0 text-xs text-muted-foreground @max-[36rem]:sr-only">
            {status}
          </span>
        )}
        <span className="flex w-14 shrink-0 justify-end">{elapsed}</span>
      </button>
      {stop ?? <span aria-hidden="true" className="ml-3 size-7 shrink-0" />}
    </div>
  )
}

/** The 32px avatar well with its glyph and corner mark. */
export function TrayAvatar({
  muted = false,
  phone = false,
  children
}: {
  /** An ended command: the glyph steps back to the disabled ink. */
  muted?: boolean
  /** The phone sheet's 36px well on the grouped card. */
  phone?: boolean
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <span
      aria-hidden="true"
      data-subagent-avatar=""
      className={cn(
        'relative flex shrink-0 items-center justify-center',
        phone ? 'size-9 rounded-[10px] bg-popover' : 'size-8 rounded-lg bg-muted',
        muted && 'text-disabled-foreground'
      )}
    >
      {children}
    </span>
  )
}

/**
 * A row's detail line: an optional status word in its tone, then the text. The
 * text changes at most once per 500ms and crossfades over 150ms (opacity only,
 * no travel).
 */
export function TrayDetail({
  word,
  wordClassName,
  text,
  live = false
}: {
  word?: string
  wordClassName?: string
  text?: string
  /** A running row: the line is throttled and crossfades. */
  live?: boolean
}): React.JSX.Element | null {
  const reduced = useReducedMotion() ?? false
  const throttled = useThrottledValue(text, DETAIL_THROTTLE_MS)
  const shown = live ? throttled : text
  if (!word && !shown) return null
  const fade = { duration: reduced ? 0 : 0.15, ease: EASE_IN_OUT }
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-[13px] leading-normal">
      {word && <span className={cn('shrink-0 font-medium', wordClassName)}>{word}</span>}
      <span className="grid min-w-0 text-muted-foreground">
        <AnimatePresence initial={false}>
          {shown && (
            <motion.span
              key={shown}
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={fade}
              data-tray-detail=""
              className="truncate [grid-area:1/1]"
            >
              {word ? `· ${shown}` : shown}
            </motion.span>
          )}
        </AnimatePresence>
      </span>
    </span>
  )
}

/** The 28px Stop button of a running row; a pending stop shows a spinner and waits. */
export function TrayStopButton({
  label,
  id,
  stopping,
  onStop,
  className,
  iconSize = 13
}: {
  label: string
  id: string
  stopping: boolean
  onStop: () => void
  /** The phone sheet's 36px button. */
  className?: string
  /** The square's box: 13 draws the design's 12px square, 15 its 14px one on the phone. */
  iconSize?: number
}): React.JSX.Element {
  const reduced = useReducedMotion() ?? false
  const pop = iconPop(reduced)
  return (
    <button
      type="button"
      aria-label={label}
      data-subagent-stop={id}
      disabled={stopping}
      onClick={onStop}
      className={cn(
        'relative ml-3 grid size-7 shrink-0 place-items-center rounded-lg text-foreground shadow-[0_0_0_0.5px_var(--popover-edge)] outline-none transition-colors hover:bg-foreground/[0.06] focus-visible:ring-2 focus-visible:ring-focus-ring motion-reduce:transition-none',
        'disabled:text-disabled-foreground disabled:opacity-60 disabled:hover:bg-transparent',
        className
      )}
    >
      <AnimatePresence initial={false}>
        <motion.span
          key={stopping ? 'stopping' : 'stop'}
          initial={pop.initial}
          animate={pop.animate}
          exit={pop.exit}
          transition={pop.transition}
          className="flex items-center justify-center [grid-area:1/1]"
        >
          {stopping ? (
            <Spinner size={14} decorative keepSpinning />
          ) : (
            <Square size={iconSize} fill="currentColor" strokeWidth={2} aria-hidden="true" />
          )}
        </motion.span>
      </AnimatePresence>
    </button>
  )
}
