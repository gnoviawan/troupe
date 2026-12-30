import { useEffect, useState } from 'react'
import { Monitor } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { WebTokenGateScreen } from '@/components/WebTokenGateScreen'
import { logFrontendError } from '@/lib/log-api'
import {
  ConnectApiError,
  type HostLinkCodePreview,
  lookupHostLinkCode,
  redeemHostLinkCode
} from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { SettingsNotice } from '../SettingsNotice'
import { hostLinkErrorMessage } from './troupe-connect-copy'

type LinkState =
  | { kind: 'loading' }
  | { kind: 'confirm'; preview: HostLinkCodePreview }
  | { kind: 'linking'; preview: HostLinkCodePreview }
  | { kind: 'linked'; displayName: string }
  | { kind: 'failed'; message: string }

function failureFrom(err: unknown, source: string): LinkState {
  const code = err instanceof ConnectApiError ? err.code : 'CONNECT_ERROR'
  void logFrontendError({ level: 'warn', message: `host link ${code}`, source })
  return { kind: 'failed', message: hostLinkErrorMessage(code) }
}

/**
 * The page a `troupe-server connect` link opens on the hosted web app. It
 * names the computer and links it only on an explicit click, never on load,
 * so a forwarded link cannot add someone else's computer silently.
 */
export function HostedLinkConfirm(props: { code: string; onDone: () => void }): React.JSX.Element {
  const { code, onDone } = props
  const { initialized, session, initialize, refresh } = useTroupeConnectStore()
  const [state, setState] = useState<LinkState>({ kind: 'loading' })

  useEffect(() => {
    void initialize()
  }, [initialize])

  // Keyed on the credential, not the session object: a store refresh (one
  // follows every link) replaces the object and must not look the used code up again.
  const sessionToken = session?.sessionToken ?? null
  const connectUrl = session?.connectUrl ?? null
  useEffect(() => {
    const current = useTroupeConnectStore.getState().session
    if (!sessionToken || !connectUrl || !current) return
    let cancelled = false
    const settled = (prev: LinkState): boolean => prev.kind === 'linking' || prev.kind === 'linked'
    setState((prev) => (settled(prev) ? prev : { kind: 'loading' }))
    lookupHostLinkCode(current, code).then(
      (preview) => {
        if (!cancelled) setState((prev) => (settled(prev) ? prev : { kind: 'confirm', preview }))
      },
      (err) => {
        if (!cancelled) {
          setState((prev) => (settled(prev) ? prev : failureFrom(err, 'HostedLinkConfirm.lookup')))
        }
      }
    )
    return () => {
      cancelled = true
    }
  }, [sessionToken, connectUrl, code])

  if (!session) {
    return initialized ? (
      <WebTokenGateScreen />
    ) : (
      <div
        className="fixed inset-0 flex items-center justify-center bg-background"
        data-testid="host-link-loading"
      >
        <Spinner size={18} />
      </div>
    )
  }

  const login = session.user?.githubLogin ?? 'you'

  const link = async (preview: HostLinkCodePreview): Promise<void> => {
    setState({ kind: 'linking', preview })
    try {
      const linked = await redeemHostLinkCode(session, code)
      setState({ kind: 'linked', displayName: linked.displayName })
      void refresh()
    } catch (err) {
      setState(failureFrom(err, 'HostedLinkConfirm.redeem'))
    }
  }

  return (
    <div
      className="fixed inset-0 flex items-center justify-center overflow-y-auto bg-background px-4 py-10"
      data-testid="host-link-confirm"
    >
      <div className="flex w-full max-w-md flex-col gap-4 rounded-lg border border-border bg-card p-6">
        {state.kind === 'loading' && (
          <div className="flex justify-center py-6">
            <Spinner size={18} />
          </div>
        )}

        {(state.kind === 'confirm' || state.kind === 'linking') && (
          <>
            <h1 className="text-base font-semibold text-foreground">
              Link {state.preview.displayName} to your account?
            </h1>
            <div className="flex items-center gap-2.5 rounded-md border border-border px-3 py-2">
              <Monitor className="size-4 shrink-0 text-muted-foreground" />
              <div className="flex min-w-0 flex-col">
                <span className="truncate text-sm font-medium text-foreground">
                  {state.preview.displayName}
                </span>
                <span className="truncate font-mono text-xs text-muted-foreground">
                  {state.preview.hostId}
                </span>
              </div>
            </div>
            <p className="text-xs text-muted-foreground">
              It joins Troupe Connect as @{login}. Link it only if you just ran{' '}
              <code className="font-mono text-foreground">troupe-server connect</code> on it
              yourself.
            </p>
            <div className="flex justify-end gap-2">
              <Button variant="ghost" size="sm" onClick={onDone}>
                Cancel
              </Button>
              <Button
                size="sm"
                disabled={state.kind === 'linking'}
                onClick={() => {
                  void link(state.preview)
                }}
              >
                {state.kind === 'linking' && <Spinner size={12} decorative className="mr-1.5" />}
                Link
              </Button>
            </div>
          </>
        )}

        {state.kind === 'linked' && (
          <>
            <h1 className="text-base font-semibold text-foreground">Linked {state.displayName}</h1>
            <p className="text-xs text-muted-foreground">
              Its terminal confirms in a few seconds. It now appears under Your computers.
            </p>
            <div className="flex justify-end">
              <Button size="sm" onClick={onDone}>
                Done
              </Button>
            </div>
          </>
        )}

        {state.kind === 'failed' && (
          <>
            <SettingsNotice tone="danger">{state.message}</SettingsNotice>
            <div className="flex justify-end">
              <Button variant="secondary" size="sm" onClick={onDone}>
                Back to Troupe Connect
              </Button>
            </div>
          </>
        )}
      </div>
    </div>
  )
}
