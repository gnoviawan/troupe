import type { DeviceAccess } from '@shared/types/generated/protocol'
import { QRCodeSVG } from 'qrcode.react'
import { useState } from 'react'
import { Check, Copy, Github, Monitor, Smartphone } from '@/components/icons'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Spinner } from '@/components/ui/spinner'
import { copyText } from '@/lib/copy-text'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { cn } from '@/lib/utils'
import { ContinueToGithub, InlineLink } from './parts'
import { fillCopy, REMOTE_ACCESS_COPY } from './remote-access-copy'

/** A muted spinner and one line ("Finish signing in…", "Linking HOME…"). */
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

// ── Step 1: Sign in ────────────────────────────────────────────────────────

export type SignInPhase = 'idle' | 'signing-in' | 'linking' | 'limit' | 'error' | 'link-error'

export interface SignInStepProps {
  name: string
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
}

export function SignInStep(props: SignInStepProps): React.JSX.Element {
  const [ownServer, setOwnServer] = useState(false)
  const [url, setUrl] = useState(props.connectUrl)
  const vars = { name: props.name }
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted-foreground">{fillCopy('setup.signIn.body', vars)}</p>
      {props.phase === 'signing-in' ? (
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
      ) : props.phase === 'linking' ? (
        <Waiting>{fillCopy('setup.signIn.linking', vars)}</Waiting>
      ) : props.phase === 'limit' ? (
        <div className="flex flex-col gap-2" data-testid="setup-limit">
          <SettingsNotice tone="warning">{fillCopy('setup.signIn.limit', vars)}</SettingsNotice>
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
      ) : (
        <>
          {props.phase === 'error' && (
            <SettingsNotice tone="danger" role="alert">
              {REMOTE_ACCESS_COPY['account.error']}
            </SettingsNotice>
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
              {fillCopy('setup.signIn.linkError', vars)}
            </SettingsNotice>
          )}
          {props.phase !== 'link-error' && (
            <Button
              type="button"
              className="w-full pointer-coarse:min-h-11"
              onClick={props.onSignIn}
            >
              <Github size={14} aria-hidden="true" />
              {REMOTE_ACCESS_COPY['setup.signIn.action']}
            </Button>
          )}
        </>
      )}
      {(props.phase === 'idle' || props.phase === 'error') && (
        <div className="flex flex-col gap-2">
          <div>
            <InlineLink aria-expanded={ownServer} onClick={() => setOwnServer((v) => !v)}>
              {REMOTE_ACCESS_COPY['setup.signIn.ownServer']}
            </InlineLink>
          </div>
          {ownServer && (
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
      )}
    </div>
  )
}

// ── Step 2: Name and access ────────────────────────────────────────────────

export type AccessChoice = 'changes' | 'view'

export interface AccessStepProps {
  nameDraft: string
  onNameChange: (name: string) => void
  choice: AccessChoice
  onChoiceChange: (choice: AccessChoice) => void
  /** Why Make changes can't be picked (administrator view only); `null` when it can. */
  changesBlocked: string | null
  /** Why this client can't change the host switch (web without host-local proof). */
  writesUnavailable: string | null
  error: string | null
  disabled: boolean
}

export function AccessStep(props: AccessStepProps): React.JSX.Element {
  const option = (
    value: AccessChoice,
    label: string,
    description: string,
    blocked: string | null
  ): React.JSX.Element => {
    const selected = props.choice === value
    return (
      <label
        className={cn(
          'flex min-h-11 items-start gap-2.5 rounded-lg px-4 py-3 transition-colors duration-150',
          selected && !blocked
            ? 'bg-foreground/[0.03] ring-1 ring-foreground/[0.12]'
            : 'ring-[0.5px] ring-border',
          blocked ? 'cursor-not-allowed opacity-80' : 'cursor-pointer'
        )}
      >
        <input
          type="radio"
          name="setup-access"
          value={value}
          className="mt-0.5 accent-foreground"
          checked={selected}
          disabled={props.disabled || Boolean(blocked)}
          onChange={() => props.onChoiceChange(value)}
        />
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-medium text-foreground">{label}</span>
          <span className="mt-0.5 block text-xs text-muted-foreground">
            {blocked ?? description}
          </span>
        </span>
      </label>
    )
  }
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="setup-computer-name">{REMOTE_ACCESS_COPY['setup.access.name']}</Label>
        <Input
          id="setup-computer-name"
          value={props.nameDraft}
          disabled={props.disabled}
          onChange={(event) => props.onNameChange(event.target.value)}
          className="pointer-coarse:h-11 pointer-coarse:text-base"
        />
      </div>
      <div
        role="radiogroup"
        aria-label={REMOTE_ACCESS_COPY['setup.access.title']}
        className="flex flex-col gap-3"
      >
        {option(
          'changes',
          REMOTE_ACCESS_COPY['devices.access.makeChanges'],
          REMOTE_ACCESS_COPY['setup.access.changes.description'],
          props.changesBlocked
        )}
        {option(
          'view',
          REMOTE_ACCESS_COPY['devices.access.viewOnly'],
          REMOTE_ACCESS_COPY['setup.access.viewOnly.description'],
          null
        )}
      </div>
      {props.writesUnavailable && !props.changesBlocked && (
        <p className="text-xs text-muted-foreground">{props.writesUnavailable}</p>
      )}
      {props.error && (
        <p role="alert" className="text-xs text-destructive">
          {props.error}
        </p>
      )}
    </div>
  )
}

// ── Step 3: Open it on another device ──────────────────────────────────────

/** A device that connected while step 3 was open. */
export interface ConnectedDevice {
  id: string
  name: string
  access: DeviceAccess
  /** Waiting for this computer's approval (a change request or a paired device). */
  needsApproval: boolean
  /** The device's six-digit code when this computer already knows it. */
  code: string | null
}

export interface OpenStepProps {
  name: string
  login: string | null
  /** The Troupe Connect app address (`https://app.usetroupe.dev`, or a self-hosted one). */
  appUrl: string
  /** `{appUrl}/c/{hostId}`; `null` hides the code. */
  hostLink: string | null
  /** The relay isn't up yet, so no phone can reach this computer: no code, a wait line. */
  connecting: boolean
  device: ConnectedDevice | null
  approving: boolean
  approvalError: string | null
  onApprove: (code: string) => void
  onDismissApproval: () => void
}

function displayLink(url: string): string {
  return url.replace(/^https?:\/\//, '')
}

function formatCode(code: string): string {
  return code.replace(/^(\d{3})(\d{3})$/, '$1 $2')
}

export function OpenStep(props: OpenStepProps): React.JSX.Element {
  const [copied, setCopied] = useState(false)
  const [manualCode, setManualCode] = useState('')
  const vars = { name: props.name, login: props.login ?? '', app: displayLink(props.appUrl) }
  const device = props.device
  const code = (device?.code ?? manualCode).trim()
  const lines = [
    fillCopy('setup.open.step1', vars),
    fillCopy('setup.open.step2', vars),
    fillCopy('setup.open.step3', vars)
  ]
  const accessLabel =
    device?.access === 'full-control'
      ? REMOTE_ACCESS_COPY['devices.access.makeChanges']
      : REMOTE_ACCESS_COPY['devices.access.viewOnly']
  const question = device
    ? REMOTE_ACCESS_COPY['setup.open.approve'].split(/(\{device\}|\{code\})/).map((part, i) =>
        part === '{device}' ? (
          <span key={`d${i}`}>{device.name}</span>
        ) : part === '{code}' ? (
          device.code ? (
            <strong
              key={`c${i}`}
              data-testid="setup-approval-code"
              className="whitespace-nowrap font-mono font-semibold tracking-wider tabular-nums text-foreground"
            >
              {formatCode(device.code)}
            </strong>
          ) : (
            <span key={`c${i}`}>…</span>
          )
        ) : (
          part
        )
      )
    : null

  return (
    <div className="flex flex-col gap-4">
      {props.hostLink && (
        <>
          <div className="flex flex-wrap items-center gap-4">
            <div className="rounded-lg bg-primary-foreground p-2" data-testid="setup-qr">
              <QRCodeSVG value={props.hostLink} size={128} level="M" marginSize={2} />
            </div>
            <ol className="flex min-w-0 flex-1 flex-col gap-2">
              {lines.map((line, i) => (
                <li key={line} className="flex items-start gap-2 text-sm text-foreground">
                  <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-foreground/[0.08] text-xs tabular-nums text-muted-foreground">
                    {i + 1}
                  </span>
                  <span className="min-w-0">{line}</span>
                </li>
              ))}
            </ol>
          </div>
          <div className="flex items-center gap-2 rounded-md bg-background px-3 py-1.5 shadow-[inset_0_0_0_0.5px_oklch(var(--border))]">
            <span className="min-w-0 flex-1 truncate font-mono text-xs text-foreground">
              {displayLink(props.hostLink)}
            </span>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              className="pointer-coarse:size-11"
              aria-label={REMOTE_ACCESS_COPY['addDevice.copy']}
              onClick={() => void copyText(props.hostLink ?? '').then((ok) => setCopied(ok))}
            >
              {copied ? <Check size={12} /> : <Copy size={12} />}
            </Button>
          </div>
        </>
      )}
      {props.connecting && (
        <div className="flex flex-col gap-1" data-testid="setup-connecting">
          <Waiting>{fillCopy('status.connecting.title', vars)}</Waiting>
          <p className="text-xs text-muted-foreground">
            {REMOTE_ACCESS_COPY['setup.open.connecting']}
          </p>
        </div>
      )}
      <div aria-live="polite" hidden={props.connecting}>
        {device ? (
          <div className="flex flex-col rounded-lg ring-[0.5px] ring-border">
            <div className="flex min-h-11 items-center gap-2.5 px-3 py-2">
              <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-foreground/[0.05] text-muted-foreground">
                <Smartphone size={14} aria-hidden="true" />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-sm font-medium text-foreground">
                  {fillCopy('setup.open.connected', { device: device.name })}
                </span>
                <span className="block text-xs text-muted-foreground">{accessLabel}</span>
              </span>
            </div>
            {device.needsApproval && (
              <div
                data-testid="setup-approval"
                className="flex flex-wrap items-center gap-2 border-t-[0.5px] border-border px-3 py-2"
              >
                <span className="min-w-0 flex-1 text-sm text-foreground">{question}</span>
                {!device.code && (
                  <Input
                    type="text"
                    inputMode="numeric"
                    maxLength={6}
                    value={manualCode}
                    disabled={props.approving}
                    onChange={(event) =>
                      setManualCode(event.target.value.replace(/\D/g, '').slice(0, 6))
                    }
                    aria-label={`Code shown on ${device.name}`}
                    placeholder="6-digit code"
                    className="h-7 w-28 font-mono text-xs tabular-nums pointer-coarse:h-11"
                  />
                )}
                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  className="pointer-coarse:min-h-11"
                  disabled={props.approving || code.length !== 6}
                  onClick={() => props.onApprove(code)}
                >
                  {REMOTE_ACCESS_COPY['devices.request.approve']}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  className="pointer-coarse:min-h-11"
                  disabled={props.approving}
                  onClick={props.onDismissApproval}
                >
                  {REMOTE_ACCESS_COPY['setup.notNow']}
                </Button>
                {props.approvalError && (
                  <p role="alert" className="w-full text-xs text-destructive">
                    {props.approvalError}
                  </p>
                )}
              </div>
            )}
          </div>
        ) : (
          <Waiting>{REMOTE_ACCESS_COPY['setup.open.waiting']}</Waiting>
        )}
      </div>
    </div>
  )
}
