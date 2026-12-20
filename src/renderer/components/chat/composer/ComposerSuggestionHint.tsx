import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'

/**
 * The agent's predicted next prompt on the empty composer's first line, in
 * the placeholder's place: `[suggestion …] [Tab]`. One line: a long
 * suggestion ends in an ellipsis and the key stays in view right after it.
 * The phone has no Tab key: there the key is a `Use` button that fills the
 * composer. Neither sends.
 *
 * Drawn over the editor (ChatComposerEditor's `overlay`), so it never moves
 * the caret or grows the field. Screen readers hear it once, politely, as a
 * sentence; the chip itself is hidden from them on the desktop.
 */
export function ComposerSuggestionHint({
  suggestion,
  phone,
  onAccept
}: {
  suggestion: string
  phone: boolean
  onAccept: () => void
}): React.JSX.Element {
  return (
    <div
      data-composer-suggestion-hint
      className="pointer-events-none absolute inset-x-0 top-0 flex items-center gap-1.5 text-base leading-relaxed pointer-fine:text-sm"
    >
      <span className="min-w-0 truncate text-muted-foreground">{suggestion}</span>
      {phone ? (
        <Button
          type="button"
          variant="outline"
          size="xs"
          onMouseDown={(event) => event.preventDefault()}
          onClick={onAccept}
          aria-label="Use suggestion"
          className="pointer-events-auto relative h-6 shrink-0 px-2 after:absolute after:-inset-2.5 after:content-['']"
        >
          Use
        </Button>
      ) : (
        <span aria-hidden="true" className="flex shrink-0">
          <Kbd className="px-1.5 py-0.5">Tab</Kbd>
        </span>
      )}
      <span className="sr-only" aria-live="polite">
        {`Suggestion: ${suggestion}. ${phone ? 'Use it with the Use button.' : 'Press Tab to use it.'}`}
      </span>
    </div>
  )
}
