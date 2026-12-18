import type { DeviceAccess } from '@shared/types/generated/protocol'
import { QRCodeSVG } from 'qrcode.react'
import { useState } from 'react'
import { Check, Copy, Github, Monitor } from '@/components/icons'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Spinner } from '@/components/ui/spinner'
import type { AllowAccess } from '@/hooks/use-device-trust'
import { copyText } from '@/lib/copy-text'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { cn } from '@/lib/utils'
import { ContinueToGithub, InlineLink } from './parts'
import { fillCopy, REMOTE_ACCESS_COPY, type RemoteAccessCopyKey } from './remote-access-copy'

/** A muted spinner and one line ("Finish signing in…", "Waiting for your phone…"). */
function Waiting({
  children,
  action
}: {
  children: React.ReactNode
  action?: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      role="status"
      className="flex min-h-11 items-center gap-2 rounded-lg px-3 py-2 ring-[0.5px] ring-border"
    >
      <Spinner size={12} decorative className="text-muted-foreground" />
      <span className="min-w-0 flex-1 text-sm text-foreground">{children}</span>
      {action}
    </div>
  )
}

/** A copy line with each filled value in the foreground ink, and `{code}` in mono. */
function Filled({
  copyKey,
  vars
}: {
  copyKey: RemoteAccessCopyKey
  vars: Record<string, string>
}): React.JSX.Element {
  const parts = REMOTE_ACCESS_COPY[copyKey].split(/(\{\w+\})/)
  return (
    <>
      {parts.map((part, i) => {
        const name = /^\{(\w+)\}$/.exec(part)?.[1]
        if (!name || !(name in vars)) return part
        return (
          <strong
            key={`${name}${i}`}
            data-testid={name === 'code' ? 'setup-approval-code' : undefined}
            className={cn(
              'font-semibold text-foreground',
              name === 'code' && 'whitespace-nowrap font-mono tracking-wider tabular-nums'
            )}
          >
            {vars[name]}
          </strong>
        )
      })}
    </>
  )
}

// ── Step 1: Sign in ────────────────────────────────────────────────────────

export type SignInPhase = 'idle' | 'signing-in' | 'linking' | 'limit' | 'error' | 'link-error'

export interface SignInStepProps {
  name: string
  /** The name typed in "This computer's name"; linking saves it. */
  nameDraft: string
  onNameChange: (name: string) => void
  phase: SignInPhase
  /** The account's other computers, offered for Disconnect at the limit. */
  limitHosts: readonly FleetHostRecord[]
  connectUrl: string
  savingConnectUrl: boolean
  /** Web poll sign-in whose tab was blocked: the GitHub start URL to open on a tap. */
  continueUrl?: string | null
  onSignIn: () => void
  onCancelSignIn: () => void
  onRetryLink: () => void
  onDisconnect: (hostId: string) => void
  onSaveConnectUrl: (url: string) => void
  onNotNow: () => void
}

export function SignInStep(props: SignInStepProps): React.JSX.Element {
  const [ownServer, setOwnServer] = useState(false)
  const [url, setUrl] = useState(props.connectUrl)
  const linkName = { name: props.nameDraft.trim() || props.name }
  const ready = props.phase === 'idle' || props.phase === 'error'
  const notNow = (
    <Button
      type="button"
      variant="ghost"
      className="pointer-coarse:min-h-11"
      onClick={props.onNotNow}
    >
      {REMOTE_ACCESS_COPY['setup.notNow']}
    </Button>
  )
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        {fillCopy('setup.signIn.body', { name: props.name })}
      </p>
      {props.phase === 'signing-in' && (
        <Waiting
          action={
            <>
              <ContinueToGithub url={props.continueUrl ?? null} />
              <Button type="button" variant="ghost" size="xs" onClick={props.onCancelSignIn}>
                {REMOTE_ACCESS_COPY['account.cancel']}
              </Button>
            </>
          }
        >
          {REMOTE_ACCESS_COPY['account.signingIn']}
        </Waiting>
      )}
      {props.phase === 'linking' && <Waiting>{fillCopy('setup.signIn.linking', linkName)}</Waiting>}
      {props.phase === 'limit' && (
        <div className="flex flex-col gap-2" data-testid="setup-limit">
          <SettingsNotice tone="warning">{fillCopy('setup.signIn.limit', linkName)}</SettingsNotice>
          <ul className="flex flex-col rounded-lg ring-[0.5px] ring-border">
            {props.limitHosts.map((host) => (
              <li
                key={host.hostId}
                className="flex min-h-11 items-center gap-2 border-b-[0.5px] border-border px-3 py-1.5 last:border-b-0"
              >
                <Monitor size={14} aria-hidden="true" className="shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1 truncate text-sm text-foreground">
                  {host.displayName}
                </span>
                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  className="pointer-coarse:min-h-11"
                  aria-label={`${REMOTE_ACCESS_COPY['setup.signIn.disconnect']} ${host.displayName}`}
                  onClick={() => props.onDisconnect(host.hostId)}
                >
                  {REMOTE_ACCESS_COPY['setup.signIn.disconnect']}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {props.phase === 'link-error' && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            <Button type="button" variant="secondary" size="xs" onClick={props.onRetryLink}>
              {REMOTE_ACCESS_COPY['account.tryAgain']}
            </Button>
          }
        >
          {fillCopy('setup.signIn.linkError', linkName)}
        </SettingsNotice>
      )}
      {props.phase === 'error' && (
        <SettingsNotice tone="danger" role="alert">
          {REMOTE_ACCESS_COPY['account.error']}
        </SettingsNotice>
      )}
      {ready ? (
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault()
            props.onSignIn()
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="setup-computer-name">{REMOTE_ACCESS_COPY['setup.signIn.name']}</Label>
            <Input
              id="setup-computer-name"
              autoFocus
              value={props.nameDraft}
              onChange={(event) => props.onNameChange(event.target.value)}
              className="pointer-coarse:h-11 pointer-coarse:text-base"
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button type="submit" className="pointer-coarse:min-h-11">
              <Github size={14} aria-hidden="true" />
              {REMOTE_ACCESS_COPY['setup.signIn.action']}
            </Button>
            {notNow}
            <span className="ml-auto">
              <InlineLink aria-expanded={ownServer} onClick={() => setOwnServer((v) => !v)}>
                {REMOTE_ACCESS_COPY['setup.signIn.ownServer']}
              </InlineLink>
            </span>
          </div>
        </form>
      ) : (
        <div className="flex items-center gap-2">{notNow}</div>
      )}
      {ready && ownServer && (
        <form
          className="flex items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            if (url.trim()) props.onSaveConnectUrl(url.trim())
          }}
        >
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <Label htmlFor="setup-connect-url" className="text-xs">
              {REMOTE_ACCESS_COPY['advanced.serverUrl']}
            </Label>
            <Input
              id="setup-connect-url"
              type="url"
              value={url}
              onChange={(event) => setUrl(event.target.value)}
              className="h-8 font-mono text-xs md:text-xs pointer-coarse:h-11 pointer-coarse:text-base"
              spellCheck={false}
            />
          </div>
          <Button
            type="submit"
            variant="secondary"
            size="xs"
            className="pointer-coarse:min-h-11"
            disabled={props.savingConnectUrl || !url.trim() || url.trim() === props.connectUrl}
          >
            {REMOTE_ACCESS_COPY['advanced.save']}
          </Button>
        </form>
      )}
    </div>
  )
}

// ── Step 2: Connect your phone ─────────────────────────────────────────────

export interface PhoneStepProps {
  name: string
  login: string | null
  /** The Troupe Connect app address (`https://app.usetroupe.dev`, or a self-hosted one). */
  appUrl: string
  /** `{appUrl}/c/{hostId}` once a phone can reach this computer; `null` while it connects. */
  hostLink: string | null
  /** Starting remote access for setup failed; Try again starts it again. */
  error: string | null
  onRetry: () => void
  onLater: () => void
}

function displayLink(url: string): string {
  return url.replace(/^https?:\/\//, '')
}

export function PhoneStep(props: PhoneStepProps): React.JSX.Element {
  const [copied, setCopied] = useState(false)
  const vars = { name: props.name, login: props.login ?? '', app: displayLink(props.appUrl) }
  const lines: RemoteAccessCopyKey[] = [
    'setup.phone.step1',
    'setup.phone.step2',
    'setup.phone.step3'
  ]
  return (
    <div className="flex flex-col gap-4">
      {props.hostLink ? (
        <>
          <div className="flex flex-wrap items-center gap-6">
            <div className="rounded-xl bg-primary-foreground p-2" data-testid="setup-qr">
              <QRCodeSVG value={props.hostLink} size={144} level="M" marginSize={2} />
            </div>
            <ol className="flex min-w-0 flex-1 flex-col gap-2.5">
              {lines.map((key, i) => (
                <li key={key} className="flex items-start gap-2 text-sm text-muted-foreground">
                  <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-foreground/[0.08] text-xs tabular-nums">
                    {i + 1}
                  </span>
                  <span className="min-w-0">
                    <Filled copyKey={key} vars={vars} />
                  </span>
                </li>
              ))}
            </ol>
          </div>
          <Waiting>{REMOTE_ACCESS_COPY['setup.phone.waiting']}</Waiting>
        </>
      ) : (
        <div className="flex flex-col gap-1" data-testid="setup-connecting">
          <Waiting>{fillCopy('status.connecting.title', vars)}</Waiting>
          <p className="text-xs text-muted-foreground">
            {REMOTE_ACCESS_COPY['status.connecting.body']}
          </p>
        </div>
      )}
      {props.error && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            <Button type="button" variant="secondary" size="xs" onClick={props.onRetry}>
              {REMOTE_ACCESS_COPY['account.tryAgain']}
            </Button>
          }
        >
          {props.error}
        </SettingsNotice>
      )}
      <div className="flex items-center gap-2">
        {props.hostLink && (
          <Button
            type="button"
            variant="ghost"
            className="pointer-coarse:min-h-11"
            onClick={() => void copyText(props.hostLink ?? '').then((ok) => setCopied(ok))}
          >
            {copied ? (
              <Check size={14} aria-hidden="true" />
            ) : (
              <Copy size={14} aria-hidden="true" />
            )}
            {REMOTE_ACCESS_COPY['setup.phone.copyLink']}
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          className="ml-auto pointer-coarse:min-h-11"
          onClick={props.onLater}
        >
          {REMOTE_ACCESS_COPY['setup.phone.later']}
        </Button>
      </div>
    </div>
  )
}

// ── A device asks to join ──────────────────────────────────────────────────

export interface ApproveStepProps {
  deviceName: string
  /** The six digits the device shows, when this computer has them live. */
  code: string | null
  /** Why Full control can't be picked (administrator view only); `null` when it can. */
  fullBlocked: string | null
  busy: boolean
  error: string | null
  onAllow: (code: string, access: AllowAccess) => void
  onDeny: () => void
}

function formatCode(code: string): string {
  return code.replace(/^(\d{3})(\d{3})$/, '$1 $2')
}

export function ApproveStep(props: ApproveStepProps): React.JSX.Element {
  const [typed, setTyped] = useState('')
  const [picked, setPicked] = useState<AllowAccess>('full')
  const access: AllowAccess = props.fullBlocked ? 'view' : picked
  const code = (props.code ?? typed).trim()
  const ready = !props.busy && code.length === 6
  const option = (
    value: AllowAccess,
    label: RemoteAccessCopyKey,
    description: RemoteAccessCopyKey,
    blocked: string | null
  ): React.JSX.Element => {
    const selected = access === value
    return (
      <button
        type="button"
        aria-pressed={selected}
        disabled={props.busy || Boolean(blocked)}
        // biome-ignore lint/a11y/noAutofocus: a device that asks moves focus to the choice
        autoFocus={selected && props.code !== null}
        onClick={() => setPicked(value)}
        className={cn(
          'flex min-h-11 items-start gap-2.5 rounded-lg px-4 py-3 text-left transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring',
          selected && !blocked
            ? 'bg-foreground/[0.03] ring-1 ring-foreground/[0.12]'
            : 'ring-[0.5px] ring-border',
          blocked ? 'cursor-not-allowed opacity-80' : 'cursor-pointer'
        )}
      >
        <span
          aria-hidden="true"
          className={cn(
            'mt-0.5 flex size-3.5 shrink-0 items-center justify-center rounded-full border',
            selected ? 'border-foreground' : 'border-input'
          )}
        >
          {selected && <span className="size-1.5 rounded-full bg-foreground" />}
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-medium text-foreground">
            {REMOTE_ACCESS_COPY[label]}
          </span>
          <span className="mt-0.5 block text-xs text-muted-foreground">
            {blocked ?? REMOTE_ACCESS_COPY[description]}
          </span>
        </span>
      </button>
    )
  }
  return (
    <form
      className="flex flex-col gap-4"
      data-testid="setup-approve"
      onSubmit={(event) => {
        event.preventDefault()
        if (ready) props.onAllow(code, access)
      }}
    >
      <p className="text-sm text-muted-foreground">
        <Filled copyKey="approve.body" vars={{ code: props.code ? formatCode(props.code) : '…' }} />
      </p>
      {props.code === null && (
        <Input
          type="text"
          inputMode="numeric"
          maxLength={6}
          autoFocus
          value={typed}
          disabled={props.busy}
          onChange={(event) => setTyped(event.target.value.replace(/\D/g, '').slice(0, 6))}
          aria-label={`Code shown on ${props.deviceName}`}
          placeholder="6-digit code"
          className="w-36 font-mono tabular-nums pointer-coarse:h-11"
        />
      )}
      <div className="grid grid-cols-2 gap-3">
        {option('full', 'approve.full', 'approve.full.description', props.fullBlocked)}
        {option('view', 'approve.view', 'approve.view.description', null)}
      </div>
      {props.error && (
        <p role="alert" className="text-xs text-destructive">
          {props.error}
        </p>
      )}
      <div className="flex items-center gap-2">
        <Button type="submit" className="pointer-coarse:min-h-11" disabled={!ready}>
          {REMOTE_ACCESS_COPY['approve.allow']}
        </Button>
        <Button
          type="button"
          variant="ghost"
          className="pointer-coarse:min-h-11"
          disabled={props.busy}
          onClick={props.onDeny}
        >
          {REMOTE_ACCESS_COPY['approve.deny']}
        </Button>
      </div>
    </form>
  )
}

// ── The device is in ───────────────────────────────────────────────────────

export interface DoneStepProps {
  name: string
  access: DeviceAccess
  /** Raising the device to Full control failed: it stays View only, and this says why. */
  error: string | null
  onDone: () => void
  onAnother: () => void
}

export function DoneStep(props: DoneStepProps): React.JSX.Element {
  const body = props.access === 'full-control' ? 'approve.done.bodyFull' : 'approve.done.bodyView'
  return (
    <div className="flex flex-col gap-4" data-testid="setup-done">
      <p className="text-sm text-muted-foreground">{fillCopy(body, { name: props.name })}</p>
      {props.error && (
        <p role="alert" className="text-xs text-destructive">
          {props.error}
        </p>
      )}
      <div className="flex items-center gap-2">
        <Button type="button" className="pointer-coarse:min-h-11" autoFocus onClick={props.onDone}>
          {REMOTE_ACCESS_COPY['approve.done.action']}
        </Button>
        <Button
          type="button"
          variant="secondary"
          className="pointer-coarse:min-h-11"
          onClick={props.onAnother}
        >
          {REMOTE_ACCESS_COPY['approve.done.another']}
        </Button>
      </div>
    </div>
  )
}
