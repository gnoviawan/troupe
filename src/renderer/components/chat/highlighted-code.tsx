import { type CSSProperties, Fragment, useEffect, useState } from 'react'
import { useSyntaxThemeId } from '@/hooks/use-syntax-theme-id'
import { type DiffTokenLine, highlightDiffText, peekDiffHighlight } from '@/lib/diff-highlight'
import { cn } from '@/lib/utils'

/** Dual-theme Shiki tokens for one line; colors flip with the app's `.dark` class. */
export function CodeTokens({ tokens }: { tokens: DiffTokenLine }): React.JSX.Element {
  return (
    <>
      {tokens.map((token, i) => (
        <span
          key={i}
          style={
            {
              '--dtok': token.light ?? 'inherit',
              '--dtok-dark': token.dark ?? token.light ?? 'inherit'
            } as CSSProperties
          }
          className={cn(
            'text-[var(--dtok)] dark:text-[var(--dtok-dark)]',
            token.italic && 'italic',
            token.bold && 'font-bold'
          )}
        >
          {token.content}
        </span>
      ))}
    </>
  )
}

/**
 * Per-line tokens for `text`, or null while loading, over budget, or for
 * plain text. A result already in the highlight cache is returned on the
 * first render, so a remounted card paints in color at once; otherwise the
 * colors swap in when Shiki finishes, without layout shift (same glyphs).
 * Tokens for an older `text` are never returned against a newer one.
 */
export function useHighlightedText(
  text: string,
  language: string,
  themeId: string
): DiffTokenLine[] | null {
  const cached = peekDiffHighlight(text, language, themeId)
  const [resolved, setResolved] = useState<{
    text: string
    language: string
    themeId: string
    lines: DiffTokenLine[] | null
  } | null>(null)
  const pending = cached === undefined

  useEffect(() => {
    if (!pending) return
    let cancelled = false
    void highlightDiffText(text, language, themeId).then((lines) => {
      if (!cancelled) setResolved({ text, language, themeId, lines })
    })
    return () => {
      cancelled = true
    }
  }, [text, language, themeId, pending])

  if (!pending) return cached
  return resolved?.text === text && resolved.language === language && resolved.themeId === themeId
    ? resolved.lines
    : null
}

interface HighlightedCodeProps {
  code: string
  /** Shiki language id, e.g. from `resolveDiffLanguage(path)`. */
  language: string
  className?: string
}

/** Read-only code block with the same Shiki themes as chat fences and diffs. */
export function HighlightedCode({
  code,
  language,
  className
}: HighlightedCodeProps): React.JSX.Element {
  const themeId = useSyntaxThemeId()
  const lines = useHighlightedText(code, language, themeId)
  return (
    <pre className={className} data-language={language}>
      {lines
        ? lines.map((tokens, i) => (
            <Fragment key={i}>
              {i > 0 && '\n'}
              <CodeTokens tokens={tokens} />
            </Fragment>
          ))
        : code}
    </pre>
  )
}
