import type { RemoteAccessLamp } from '@shared/remote-access/status'
import { Info } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import { REMOTE_ACCESS_COPY } from './remote-access-copy'

const LAMP_CLASS: Record<Exclude<RemoteAccessLamp, 'spinner' | 'none'>, string> = {
  connection: 'bg-connection',
  muted: 'bg-muted-foreground/50',
  warning: 'bg-warning'
}

/** The 6px status lamp (`docs/design/status.md`). `none` renders nothing. */
export function Lamp({ lamp }: { lamp: RemoteAccessLamp }): React.JSX.Element | null {
  if (lamp === 'none') return null
  if (lamp === 'spinner') return <Spinner size={9} decorative className="text-muted-foreground" />
  return (
    <span
      aria-hidden="true"
      data-lamp={lamp}
      className={cn('size-1.5 shrink-0 rounded-full', LAMP_CLASS[lamp])}
    />
  )
}

/** A neutral tag such as "This computer" or "This device". */
export function Tag({ children }: { children: React.ReactNode }): React.JSX.Element {
  return (
    <span className="inline-flex shrink-0 items-center rounded-md bg-foreground/[0.08] px-1.5 py-0.5 text-xs font-medium text-foreground">
      {children}
    </span>
  )
}

/** A quiet in-text link button ("Change", "Sign in", "Let devices make changes"). */
export function InlineLink({
  children,
  onClick,
  ...props
}: React.ButtonHTMLAttributes<HTMLButtonElement>): React.JSX.Element {
  return (
    <Button
      type="button"
      variant="link"
      size="xs"
      className="h-auto p-0 align-baseline text-xs text-foreground underline underline-offset-2"
      onClick={onClick}
      {...props}
    >
      {children}
    </Button>
  )
}

/**
 * Why a control is disabled, under it (spec section 4): one muted line and,
 * when another control on the page causes it, a **Change** link that focuses
 * that control.
 */
export function ConflictReason({
  reason,
  onChange,
  changeLabel = REMOTE_ACCESS_COPY['conflict.change'],
  id
}: {
  reason: string
  onChange?: () => void
  changeLabel?: string
  id?: string
}): React.JSX.Element {
  return (
    <p id={id} className="mt-1 flex items-start gap-1.5 text-xs leading-4 text-muted-foreground">
      <Info size={12} aria-hidden="true" className="mt-0.5 shrink-0" />
      <span>
        {reason}
        {onChange && (
          <>
            {' '}
            <InlineLink onClick={onChange}>{changeLabel}</InlineLink>
          </>
        )}
      </span>
    </p>
  )
}

/**
 * "Continue to GitHub": a web poll sign-in whose tab the browser blocked. A
 * real link, so the tap that follows opens the GitHub tab inside its gesture.
 * One tap only: the Connect worker spends the start ticket on its first open,
 * so the link goes away once the browser has followed it.
 */
export function ContinueToGithub({ url }: { url: string | null }): React.JSX.Element | null {
  if (!url) return null
  return (
    <Button asChild variant="secondary" size="xs" className="pointer-coarse:min-h-11">
      <a
        href={url}
        target="_blank"
        rel="noopener noreferrer"
        data-testid="continue-to-github"
        onClick={() => {
          setTimeout(() => useTroupeConnectStore.setState({ signInContinueUrl: null }), 0)
        }}
      >
        {REMOTE_ACCESS_COPY['account.continueToGithub']}
      </a>
    </Button>
  )
}

/** A copy string with `backtick` spans drawn as inline code (a command to run). */
export function CopyWithCode({ text }: { text: string }): React.JSX.Element {
  return (
    <>
      {text.split('`').map((part, i) =>
        i % 2 === 1 ? (
          <code
            key={part}
            className="rounded-sm bg-muted px-1.5 py-0.5 font-mono text-foreground [overflow-wrap:anywhere]"
          >
            {part}
          </code>
        ) : (
          part
        )
      )}
    </>
  )
}
