import { useEffect, useState } from 'react'
import { Check } from '@/components/icons'
import { Lamp } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { deviceClientIdentity } from '@/lib/device-auth'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import {
  LOCAL_HOST_ID,
  loadOfflineHostChats,
  type OfflineCachedChatSummary
} from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import { savedHostsStore } from '@/lib/saved-hosts'
import { isHostedWebClient } from '@/lib/troupe-connect/hosted-mode'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useWebAuthGate, type WebAuthGateStatus } from '@/lib/web-auth-gate'
import {
  type ConnectionChannelState,
  useShownConnectionStore
} from '@/stores/connection-status-store'

/**
 * Opening {name}: what the web home shows after Open, in place of a blank
 * "Loading…" (build contract 2026-12-18, mockup `Phone.dc.html`). Three steps
 * follow the real connection: the computer was reached, this device is
 * allowed, its projects and chats load. A device the computer has not allowed
 * yet shows the code to check there. The Rune twin is `opening_view.rs`.
 */

/** Where opening a computer stands. */
export type OpeningPhase =
  | { kind: 'reaching' }
  | { kind: 'waiting'; code: string | null }
  | { kind: 'loading' }

export function openingPhase(
  channel: ConnectionChannelState,
  gate: { status: WebAuthGateStatus; approvalCode: string | null }
): OpeningPhase {
  if (gate.status === 'waiting') return { kind: 'waiting', code: gate.approvalCode }
  // The control socket is up only once the computer accepted this device.
  if (channel === 'connected') return { kind: 'loading' }
  return { kind: 'reaching' }
}

type StepState = 'done' | 'active' | 'todo'

const STEP_STATES: Record<'reaching' | 'loading', [StepState, StepState, StepState]> = {
  reaching: ['active', 'todo', 'todo'],
  loading: ['done', 'done', 'active']
}

/** Cached chats the screen lists while the computer loads. */
const CACHED_CHATS_SHOWN = 3

/** True when the web home's page opened another computer (`switchHost`). */
export function isOpeningFromHome(): boolean {
  return isHostedWebClient() && getActiveHostId() !== LOCAL_HOST_ID
}

function back(): void {
  void logFrontendError({
    level: 'info',
    source: 'OpeningScreen',
    message: 'back to Your computers'
  })
  switchHost(LOCAL_HOST_ID)
}

/** The computer's name: its saved record, else the account's record, else its id. */
function useComputerName(hostId: string): string {
  const fleetName = useTroupeConnectStore(
    (s) => s.fleetHosts.find((h) => h.hostId === hostId)?.displayName ?? null
  )
  const [savedName, setSavedName] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    void savedHostsStore()
      .getHost(hostId)
      .then((host) => {
        if (live) setSavedName(host?.displayName ?? null)
      })
      .catch(() => {})
    return () => {
      live = false
    }
  }, [hostId])
  return savedName ?? fleetName ?? hostId
}

function useCachedChats(hostId: string): OfflineCachedChatSummary[] {
  const [chats, setChats] = useState<OfflineCachedChatSummary[]>([])
  useEffect(() => {
    let live = true
    void loadOfflineHostChats(hostId)
      .then((rows) => {
        if (!live) return
        const newest = [...rows].sort((a, b) => (b.updatedAt ?? 0) - (a.updatedAt ?? 0))
        setChats(newest.slice(0, CACHED_CHATS_SHOWN))
      })
      .catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: 'OpeningScreen',
          message: `reading cached chats failed: ${error instanceof Error ? error.message : String(error)}`
        })
      })
    return () => {
      live = false
    }
  }, [hostId])
  return chats
}

export function OpeningScreen({ hostId }: { hostId: string }): React.JSX.Element {
  const channel = useShownConnectionStore((s) => s.controlChannel)
  const gate = useWebAuthGate()
  const name = useComputerName(hostId)
  const chats = useCachedChats(hostId)
  const phase = openingPhase(channel, gate)

  return (
    <div
      data-testid="opening-screen"
      className="fixed inset-0 flex flex-col items-center overflow-y-auto overscroll-contain bg-background px-6 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))]"
    >
      <div className="my-auto flex w-full max-w-sm flex-col gap-6">
        {phase.kind === 'waiting' ? (
          <Waiting name={name} code={phase.code} />
        ) : (
          <>
            <h1 className="text-lg font-semibold text-foreground">
              {fillCopy('opening.title', { name })}
            </h1>
            <ol aria-live="polite" className="flex flex-col gap-3">
              {(
                [
                  fillCopy('opening.reached', { name }),
                  REMOTE_ACCESS_COPY['opening.allowed'],
                  REMOTE_ACCESS_COPY['opening.loading']
                ] as const
              ).map((label, i) => (
                <OpeningStep key={label} label={label} state={STEP_STATES[phase.kind][i]} />
              ))}
            </ol>
            {chats.length > 0 && (
              <ul className="flex flex-col gap-2" data-testid="opening-cached-chats">
                {chats.map((chat) => (
                  <li
                    key={chat.chatId}
                    className="flex flex-col gap-0.5 rounded-lg bg-card px-3 py-2 ring-[0.5px] ring-border"
                  >
                    <span className="truncate text-sm text-foreground">{chat.title}</span>
                    {chat.updatedAt !== null && (
                      <span className="text-xs tabular-nums text-muted-foreground">
                        {formatRelativeTimeFromMs(chat.updatedAt)}
                      </span>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
        <Button type="button" variant="ghost" className="w-full pointer-coarse:h-11" onClick={back}>
          {REMOTE_ACCESS_COPY['opening.back']}
        </Button>
      </div>
    </div>
  )
}

function OpeningStep({ label, state }: { label: string; state: StepState }): React.JSX.Element {
  return (
    <li
      aria-current={state === 'active' ? 'step' : undefined}
      data-state={state}
      className="flex items-center gap-3 text-sm"
    >
      {state === 'done' ? (
        <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-success/15 text-success">
          <Check size={12} aria-hidden />
        </span>
      ) : state === 'active' ? (
        <span className="flex size-5 shrink-0 items-center justify-center">
          <Spinner size={14} decorative />
        </span>
      ) : (
        <span aria-hidden className="size-5 shrink-0 rounded-full border border-border" />
      )}
      <span className={state === 'todo' ? 'text-muted-foreground' : 'text-foreground'}>
        {label}
      </span>
    </li>
  )
}

function Waiting({ name, code }: { name: string; code: string | null }): React.JSX.Element {
  return (
    <>
      <div className="flex flex-col gap-2">
        <h1 className="text-lg font-semibold text-foreground">
          {fillCopy('opening.waiting.title', { name })}
        </h1>
        <p className="text-sm text-muted-foreground">
          {fillCopy('opening.waiting.body', { name, device: deviceClientIdentity().name })}
        </p>
      </div>
      {code && (
        <p
          data-testid="opening-approval-code"
          className="self-center rounded-lg bg-card px-6 py-3 font-mono text-2xl font-semibold tracking-widest tabular-nums text-foreground ring-[0.5px] ring-border"
        >
          {code}
        </p>
      )}
      <p
        role="status"
        className="flex items-center justify-center gap-2 text-sm text-muted-foreground"
      >
        <Lamp lamp="warning" />
        {fillCopy('opening.waiting.status', { name })}
      </p>
    </>
  )
}

/** The way back to Your computers over a gate the opened computer shows. */
export function BackToComputersBar(): React.JSX.Element | null {
  if (!isOpeningFromHome()) return null
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-6 z-50 flex justify-center">
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="pointer-events-auto pointer-coarse:h-11"
        onClick={back}
      >
        {REMOTE_ACCESS_COPY['opening.back']}
      </Button>
    </div>
  )
}
