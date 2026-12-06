/**
 * "History 2/6" above the composer input while a recalled prompt is shown
 * (ArrowUp / ArrowDown prompt history). A caption: 12/16, muted ink.
 */
export function ComposerHistoryHint({
  index,
  total
}: {
  index: number
  total: number
}): React.JSX.Element {
  return (
    <div
      data-composer-history-hint
      aria-live="polite"
      className="px-[18px] pt-2.5 text-xs leading-4 tabular-nums text-muted-foreground"
    >
      History {index}/{total}
    </div>
  )
}
