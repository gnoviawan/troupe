import { useEffect, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { getAcpTransport } from '@/lib/acp-transport'
import type { PendingQuestion } from '@/stores/acp-store'
import { PROMPT_PANEL_CLASS } from './chat-layout'

/** The password stays in this DOM field until it goes directly to the host. */
export function SecretCard({
  question,
  autoFocus = false
}: {
  question: PendingQuestion
  /** Move focus to the field whenever this becomes true. */
  autoFocus?: boolean
}): React.JSX.Element {
  const field = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const name = question.questionId.split(':')[1]
  useEffect(() => {
    if (autoFocus) field.current?.focus()
  }, [autoFocus])
  const submit = async (cancel: boolean): Promise<void> => {
    if (busy) return
    const value = cancel ? null : (field.current?.value ?? '')
    if (value !== null && [...value].length < 4) {
      setError('Credential requires at least 4 characters.')
      return
    }
    setBusy(true)
    setError('')
    if (field.current) field.current.value = ''
    try {
      await getAcpTransport().answerSecret(question.questionId, question.sessionId, value)
    } catch {
      setError('Could not save credential. Try again.')
    } finally {
      setBusy(false)
    }
  }
  return (
    <form
      className={PROMPT_PANEL_CLASS}
      data-approval-prompt={`question:${question.questionId}`}
      onSubmit={(event) => {
        event.preventDefault()
        void submit(false)
      }}
    >
      <h3>{name}</h3>
      <p>{question.question}</p>
      <Input
        ref={field}
        type="password"
        aria-label={name}
        autoComplete="off"
        spellCheck={false}
        disabled={busy}
      />
      {error && (
        <p role="alert" className="text-destructive">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" disabled={busy}>
          Save
        </Button>
        <Button
          type="button"
          variant="outline"
          disabled={busy}
          onClick={() => {
            void submit(true)
          }}
        >
          Cancel
        </Button>
      </div>
    </form>
  )
}
