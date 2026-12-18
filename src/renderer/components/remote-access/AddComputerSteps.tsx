import { type FormEvent, useEffect, useId, useState } from 'react'
import { Check, Copy } from '@/components/icons'
import { InlineLink, Lamp } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SEGMENTED_TRACK_CLASS, segmentClass } from '@/components/ui/panel-styles'
import { Spinner } from '@/components/ui/spinner'
import { DEVICE_TRUST_COPY } from '@/hooks/device-trust-helpers'
import { openConnectLink } from '@/lib/connect-link'
import { copyText } from '@/lib/copy-text'
import { logFrontendError } from '@/lib/log-api'
import { openerApi } from '@/lib/tauri-opener-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import type { PendingHeadlessHostRequest } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'

/**
 * Add a computer: the three ways to bring another computer into this account
 * (build contract 2026-12-18, mockup `AddComputer.dc.html`). It has a screen:
 * install and sign in, it appears by itself. It's a server: run the request
 * command there and approve its code here. I have a link: paste a pairing
 * link. The Rune twin is `add_computer_view.rs`. Only the steps: the sheet,
 * page or card around them owns the title and Close.
 */

export type AddComputerTab = 'screen' | 'server' | 'link'

const TABS: readonly AddComputerTab[] = ['screen', 'server', 'link']

/** The stable release page, where Troupe is downloaded. */
export const TROUPE_DOWNLOAD_URL = 'https://github.com/gnoviawan/troupe/releases/latest'

/** How often the account is read while these steps show, so a new computer appears by itself. */
export const ADD_COMPUTER_WATCH_MS = 5000

const TAB_LABEL = {
  screen: 'addComputer.tab.screen',
  server: 'addComputer.tab.server',
  link: 'addComputer.tab.link'
} as const

/** The pending join request a typed code belongs to. */
function joinRequestForCode(
  requests: readonly PendingHeadlessHostRequest[],
  code: string
): PendingHeadlessHostRequest | null {
  return requests.find((r) => r.code.replace(/\D/g, '') === code) ?? null
}

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'AddComputerSteps', message })
}

export interface AddComputerStepsProps {
  initialTab?: AddComputerTab
  /** A pasted link was opened; the container may close. */
  onLinkOpened?: () => void
}

export function AddComputerSteps(props: AddComputerStepsProps): React.JSX.Element {
  const [tab, setTab] = useState<AddComputerTab>(props.initialTab ?? 'screen')
  const login = useTroupeConnectStore((s) => s.session?.user?.githubLogin ?? null)
  const id = useId()

  // Watch the account while the steps show: a computer that signs in, or a
  // server that asks to join, shows up without a manual refresh.
  useEffect(() => {
    if (!login) return
    const refresh = (): void => void useTroupeConnectStore.getState().refresh()
    const timer = window.setInterval(refresh, ADD_COMPUTER_WATCH_MS)
    return () => window.clearInterval(timer)
  }, [login])

  return (
    <div className="flex flex-col gap-5" data-testid="add-computer-steps" data-tab={tab}>
      <div
        role="tablist"
        aria-label={REMOTE_ACCESS_COPY['addComputer.title']}
        className={`grid grid-cols-3 ${SEGMENTED_TRACK_CLASS}`}
      >
        {TABS.map((value) => (
          <button
            key={value}
            type="button"
            role="tab"
            id={`${id}-tab-${value}`}
            aria-selected={tab === value}
            aria-controls={`${id}-panel`}
            onClick={() => setTab(value)}
            className={`h-8 justify-center pointer-coarse:h-11 ${segmentClass(tab === value)}`}
          >
            {REMOTE_ACCESS_COPY[TAB_LABEL[value]]}
          </button>
        ))}
      </div>
      <div role="tabpanel" id={`${id}-panel`} aria-labelledby={`${id}-tab-${tab}`}>
        {tab === 'link' ? (
          <LinkTab onLinkOpened={props.onLinkOpened} />
        ) : !login ? (
          <p className="text-sm text-muted-foreground">
            {REMOTE_ACCESS_COPY['popover.open.signedOut']}
          </p>
        ) : tab === 'screen' ? (
          <ScreenTab login={login} />
        ) : (
          <ServerTab login={login} />
        )}
      </div>
    </div>
  )
}

const STEPS_CLASS = 'flex list-decimal flex-col gap-2.5 pl-5 text-sm text-foreground'

function ScreenTab({ login }: { login: string }): React.JSX.Element {
  return (
    <div className="flex flex-col gap-4">
      <ol className={STEPS_CLASS}>
        <li>
          {REMOTE_ACCESS_COPY['addComputer.screen.step1']}{' '}
          <InlineLink
            className="h-auto p-0 align-baseline text-sm text-foreground underline underline-offset-2"
            onClick={() => {
              log('info', 'opening the Troupe download page')
              void openerApi.openUrlWithSystemBrowser(TROUPE_DOWNLOAD_URL)
            }}
          >
            {REMOTE_ACCESS_COPY['addComputer.screen.download']}
          </InlineLink>
        </li>
        <li>{fillCopy('addComputer.screen.step2', { login })}</li>
        <li>{REMOTE_ACCESS_COPY['addComputer.screen.step3']}</li>
      </ol>
      <div
        role="status"
        className="flex min-h-11 items-center gap-2 rounded-lg px-3 py-2 text-sm text-muted-foreground ring-[0.5px] ring-border"
      >
        <Spinner size={12} decorative className="text-muted-foreground" />
        {fillCopy('addComputer.screen.watching', { login })}
      </div>
    </div>
  )
}

function ServerTab({ login }: { login: string }): React.JSX.Element {
  const approvePendingHost = useTroupeConnectStore((s) => s.approvePendingHost)
  const [code, setCode] = useState('')
  const [copied, setCopied] = useState(false)
  const [approving, setApproving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [joined, setJoined] = useState<string | null>(null)
  const command = fillCopy('addComputer.server.command', { login })
  const codeId = useId()

  const approve = async (event: FormEvent): Promise<void> => {
    event.preventDefault()
    if (code.length !== 6 || approving) return
    setError(null)
    setJoined(null)
    const connect = useTroupeConnectStore.getState()
    let request = joinRequestForCode(connect.pendingRequests, code)
    setApproving(true)
    try {
      if (!request) {
        // The request may be newer than the last read of the account.
        await connect.refresh()
        request = joinRequestForCode(useTroupeConnectStore.getState().pendingRequests, code)
      }
      if (!request) {
        log('warn', 'no join request matches the typed code')
        setError(DEVICE_TRUST_COPY.approvalCodeInvalid)
        return
      }
      log('info', 'approving a server join request')
      if (await approvePendingHost(request.requestId, code)) {
        setJoined(request.displayName)
        setCode('')
      } else {
        log('warn', 'approving a server join request failed')
        setError(useTroupeConnectStore.getState().error ?? DEVICE_TRUST_COPY.approvalCodeInvalid)
      }
    } finally {
      setApproving(false)
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <ol className={STEPS_CLASS}>
        <li>
          <div className="flex flex-col gap-2">
            <span>{REMOTE_ACCESS_COPY['addComputer.server.step1']}</span>
            <div className="flex items-center gap-2">
              <code className="min-w-0 grow break-all rounded-lg bg-foreground/[0.03] px-3 py-2 font-mono text-xs text-foreground ring-[0.5px] ring-border">
                {command}
              </code>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="shrink-0 gap-1.5"
                onClick={() =>
                  void copyText(command).then((ok) => {
                    setCopied(ok)
                    if (ok) log('info', 'copied the server join command')
                  })
                }
              >
                {copied ? <Check size={12} aria-hidden /> : <Copy size={12} aria-hidden />}
                {REMOTE_ACCESS_COPY['addComputer.copy']}
              </Button>
            </div>
          </div>
        </li>
        <li>
          <form className="flex flex-col gap-2" onSubmit={(e) => void approve(e)}>
            <label htmlFor={codeId}>{REMOTE_ACCESS_COPY['addComputer.server.step2']}</label>
            <div className="flex items-center gap-2">
              <Input
                id={codeId}
                inputMode="numeric"
                autoComplete="one-time-code"
                placeholder="000 000"
                value={code}
                onChange={(e) => setCode(e.target.value.replace(/\D/g, '').slice(0, 6))}
                className="w-40 font-mono tracking-[0.2em]"
              />
              <Button type="submit" size="sm" disabled={code.length !== 6 || approving}>
                {approving && <Spinner size={12} decorative />}
                {REMOTE_ACCESS_COPY['addComputer.server.approve']}
              </Button>
            </div>
          </form>
        </li>
      </ol>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      {joined && (
        <div
          role="status"
          className="flex min-h-11 items-center gap-2 rounded-lg px-3 py-2 text-sm text-foreground ring-[0.5px] ring-border"
        >
          <Lamp lamp="connection" />
          {fillCopy('addComputer.server.joined', { server: joined })}
        </div>
      )}
    </div>
  )
}

function LinkTab({ onLinkOpened }: { onLinkOpened?: () => void }): React.JSX.Element {
  const [link, setLink] = useState('')
  const [error, setError] = useState<string | null>(null)
  const linkId = useId()

  const connect = (event: FormEvent): void => {
    event.preventDefault()
    const failure = openConnectLink(link, isTauriContext())
    setError(failure)
    if (failure) return
    setLink('')
    onLinkOpened?.()
  }

  return (
    <form className="flex flex-col gap-3" onSubmit={connect}>
      <label htmlFor={linkId} className="text-sm text-foreground">
        {REMOTE_ACCESS_COPY['addComputer.link.label']}
      </label>
      <div className="flex items-center gap-2">
        <Input
          id={linkId}
          type="url"
          placeholder="https://…/#pair=…"
          value={link}
          onChange={(e) => setLink(e.target.value)}
          className="min-w-0 grow"
        />
        <Button type="submit" variant="outline" size="sm" disabled={!link.trim()}>
          {REMOTE_ACCESS_COPY['addComputer.link.connect']}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <p className="text-xs text-muted-foreground">{REMOTE_ACCESS_COPY['addComputer.link.note']}</p>
    </form>
  )
}
