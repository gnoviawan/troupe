import { cn } from '@/lib/utils'

/**
 * Blue count pill (the one primary-fill count look): git change counts on
 * the tool strip Changes button and the Git Changes tab. Height, min width, type size and
 * position stay at the call site.
 */
export function CountBadge({
  count,
  max,
  className,
  'data-testid': testId
}: {
  count: number
  /** Show `${max}+` above this value. No cap when unset. */
  max?: number
  className?: string
  'data-testid'?: string
}): React.JSX.Element {
  return (
    <span
      data-testid={testId}
      className={cn(
        'flex items-center justify-center rounded-full bg-primary-fill px-1 font-semibold leading-none tabular-nums text-primary-foreground',
        className
      )}
    >
      {max !== undefined && count > max ? `${max}+` : count}
    </span>
  )
}

/**
 * The quiet count pill: a muted surface, foreground digits and a 0.5px
 * hairline. For counts that are not waiting on the user (Notes).
 */
export function NeutralCountBadge({
  count,
  max,
  className,
  'data-testid': testId
}: {
  count: number
  max?: number
  className?: string
  'data-testid'?: string
}): React.JSX.Element {
  return (
    <span
      data-testid={testId}
      className={cn(
        'flex items-center justify-center rounded-full border-[0.5px] border-border bg-muted px-1 font-semibold leading-none tabular-nums text-foreground',
        className
      )}
    >
      {max !== undefined && count > max ? `${max}+` : count}
    </span>
  )
}
