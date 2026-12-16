import { Kbd } from '@/components/ui/kbd'

/**
 * "Tab to use suggestion" above the composer input while the agent's
 * predicted next prompt shows in the empty field. A caption like the history
 * hint (12/16, muted ink); on the phone, which has no Tab key, the caption is
 * a button that fills the composer. Neither sends.
 */
export function ComposerSuggestionHint({
  phone,
  onAccept
}: {
  phone: boolean
  onAccept: () => void
}): React.JSX.Element {
  if (phone) {
    return (
      <button
        type="button"
        data-composer-suggestion-hint
        onClick={onAccept}
        aria-label="Use suggestion"
        className="mx-[18px] mt-2.5 block text-left text-xs leading-4 text-muted-foreground"
      >
        Tap to use suggestion
      </button>
    )
  }
  return (
    <div
      data-composer-suggestion-hint
      aria-live="polite"
      className="flex items-center gap-1 px-[18px] pt-2.5 text-xs leading-4 text-muted-foreground"
    >
      <Kbd className="px-1.5 py-0.5">Tab</Kbd>
      to use suggestion
    </div>
  )
}
