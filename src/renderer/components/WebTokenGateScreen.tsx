/**
 * Web auth token-entry & Troupe Connect sign-in screen (issue #854, #2386).
 *
 * When opening `app.usetroupe.dev` or a remote `troupe-server` in a fresh
 * browser without a saved device credential, users can either:
 *   1. Click "Sign in with GitHub" (Troupe Connect) to automatically discover
 *      their linked computers and enroll this browser via a DPoP-bound
 *      `connectGrant` (zero QR codes or terminal tokens needed), OR
 *   2. Paste a local server access token manually.
 */

import { type FormEvent, useRef, useState } from 'react'
import { ContinueToGithub } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { logFrontendError } from '@/lib/log-api'
import {
  buildGithubOAuthStartUrl,
  ConnectApiError,
  fetchConnectMeta
} from '@/lib/troupe-connect/client'
import { isHostedWebClient } from '@/lib/troupe-connect/hosted-mode'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import {
  closeSignInTab,
  currentPageSignInRoute,
  openSignInTab
} from '@/lib/troupe-connect/web-oauth'
import { satisfyWebAuthWithConnect, submitWebAuthToken, useWebAuthGate } from '@/lib/web-auth-gate'

/**
 * The name the direct-origin screen gives this computer: the page's host. A
 * server opened through its own address (for example a cloudflared tunnel) is
 * this page, so its name is the address the user typed.
 */
function thisComputerName(): string {
  return typeof window === 'undefined' ? '' : window.location.host
}

export function WebTokenGateScreen(): React.JSX.Element {
  const gate = useWebAuthGate()
  // The hosted app (app.usetroupe.dev) has no server of its own: its card
  // signs in to reach the fleet. Any other page is the server itself, so the
  // card names this computer and Connect sign-in opens it directly.
  const hosted = isHostedWebClient()
  const [token, setToken] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [connectBusy, setConnectBusy] = useState(false)
  /** Which sign-in attempt owns `connectBusy`: a cancelled poll ends later, quietly. */
  const attemptRef = useRef(0)
  /** A poll sign-in is out: its GitHub tab, or the link to open it, is in play. */
  const [polling, setPolling] = useState(false)
  const continueUrl = useTroupeConnectStore((s) => s.signInContinueUrl)

  const handleConnectSignIn = async (): Promise<void> => {
    if (connectBusy || gate.submitting) return
    const attempt = ++attemptRef.current
    setConnectBusy(true)
    setError(null)
    // A page Connect does not redirect back to (a self-hosted server) signs
    // in with the poll flow. Its GitHub tab opens now, inside the click's
    // gesture, before anything awaits.
    let tab =
      currentPageSignInRoute(useTroupeConnectStore.getState().meta) === 'poll'
        ? openSignInTab()
        : null
    let route: 'redirect' | 'poll' = 'redirect'
    try {
      const connectUrl = useTroupeConnectStore.getState().connectUrl
      const meta = await fetchConnectMeta(connectUrl).catch(() => null)
      route = currentPageSignInRoute(meta)
      if (meta?.devAuthEnabled) {
        closeSignInTab(tab)
        tab = null
        const ok = await useTroupeConnectStore.getState().signInDevOrToken({
          devLogin: 'gnoviawan'
        })
        if (ok) {
          satisfyWebAuthWithConnect()
          return
        }
        setError(useTroupeConnectStore.getState().error ?? 'Could not sign in to Troupe Connect.')
        return
      }
      if (route === 'poll') {
        setPolling(true)
        const ok = await useTroupeConnectStore.getState().signInViaBrowserTab(tab)
        tab = null
        if (attempt !== attemptRef.current) return
        if (ok) {
          satisfyWebAuthWithConnect()
          return
        }
        const state = useTroupeConnectStore.getState()
        // Cancelled (no error): back to the buttons quietly.
        if (state.error) setError(state.error)
        return
      }
      closeSignInTab(tab)
      tab = null
      if (typeof window !== 'undefined') {
        window.location.assign(buildGithubOAuthStartUrl(connectUrl))
      }
    } catch (err) {
      closeSignInTab(tab)
      void logFrontendError({
        level: 'warn',
        message: err instanceof Error ? err.message : String(err),
        source: 'WebTokenGateScreen.connect'
      })
      setError(
        err instanceof ConnectApiError && err.code === 'OAUTH_ORIGIN_UNAVAILABLE'
          ? err.message
          : 'Could not reach Troupe Connect. Try again.'
      )
    } finally {
      if (attempt === attemptRef.current) {
        setConnectBusy(false)
        setPolling(false)
      }
    }
  }

  const cancelConnectSignIn = (): void => {
    ++attemptRef.current
    useTroupeConnectStore.getState().cancelSignIn()
    setConnectBusy(false)
    setPolling(false)
  }

  const handleSubmit = async (event: FormEvent): Promise<void> => {
    event.preventDefault()
    const trimmed = token.trim()
    if (trimmed.length === 0 || gate.submitting) {
      setError('Enter the access token from your server.')
      return
    }
    setError(null)
    try {
      const outcome = await submitWebAuthToken(trimmed)
      if (outcome === 'invalid') {
        setError('Invalid token — check and try again.')
      } else if (outcome === 'error') {
        setError('Could not reach the server. Try again.')
      }
    } catch (err) {
      void logFrontendError({
        level: 'warn',
        message: err instanceof Error ? err.message : String(err),
        source: 'WebTokenGateScreen'
      })
      setError('Could not reach the server. Try again.')
    }
  }

  return (
    <div className="fixed inset-0 flex flex-col items-center overflow-y-auto overscroll-contain bg-background px-6 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))]">
      <div className="my-auto flex w-full max-w-sm flex-col gap-5">
        <div className="flex flex-col gap-3 rounded-lg border border-border bg-card p-4">
          {hosted ? (
            <div className="flex flex-col gap-1">
              <span className="text-sm font-medium text-foreground">Sign in to Troupe Connect</span>
              <span className="text-xs text-muted-foreground">
                Open your linked computers and GitHub repositories without pasting a server token.
              </span>
            </div>
          ) : (
            <div className="flex flex-col gap-1">
              <h2 className="text-sm font-medium text-foreground">
                {fillCopy('direct.title', { name: thisComputerName() })}
              </h2>
              <span className="text-xs text-muted-foreground">
                {REMOTE_ACCESS_COPY['direct.body']}
              </span>
            </div>
          )}
          <Button
            type="button"
            disabled={connectBusy || gate.submitting}
            onClick={() => {
              void handleConnectSignIn()
            }}
            className="w-full pointer-coarse:h-11"
          >
            {connectBusy ? <Spinner size={16} decorative className="mr-2" /> : null}
            {connectBusy
              ? hosted
                ? 'Signing in…'
                : REMOTE_ACCESS_COPY['direct.signingIn']
              : hosted
                ? 'Sign in with GitHub'
                : REMOTE_ACCESS_COPY['direct.signIn']}
          </Button>
          {polling ? (
            <div className="flex flex-wrap items-center justify-between gap-2" role="status">
              <span className="text-xs text-muted-foreground">
                {REMOTE_ACCESS_COPY['account.signingIn']}
              </span>
              <span className="flex items-center gap-2">
                <ContinueToGithub url={continueUrl} />
                <Button type="button" variant="ghost" size="xs" onClick={cancelConnectSignIn}>
                  {REMOTE_ACCESS_COPY['account.cancel']}
                </Button>
              </span>
            </div>
          ) : null}
          {hosted && error ? (
            <p role="alert" className="text-xs text-destructive">
              {error}
            </p>
          ) : null}
        </div>

        {!hosted && (
          <>
            <div className="flex items-center gap-3" aria-hidden="true">
              <div className="h-[0.5px] flex-1 bg-border" />
              <span className="text-xs text-muted-foreground">or</span>
              <div className="h-[0.5px] flex-1 bg-border" />
            </div>

            <form
              className="flex w-full flex-col gap-4"
              onSubmit={(event) => {
                void handleSubmit(event)
              }}
              aria-label="Server access token"
            >
              <div className="flex flex-col gap-1.5 text-center">
                <h1 className="text-lg font-semibold text-foreground">
                  Server access token required
                </h1>
                <p className="text-sm text-muted-foreground">
                  This Troupe server requires a token. Paste the token from your bootstrap link or
                  server console.
                </p>
              </div>
              <Input
                type="password"
                name="access-token"
                value={token}
                autoComplete="off"
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
                enterKeyHint="go"
                aria-label="Access token"
                placeholder="Paste token"
                onChange={(e) => setToken(e.target.value)}
                disabled={gate.submitting || connectBusy}
              />
              {error ? (
                <p role="alert" className="text-sm text-destructive">
                  {error}
                </p>
              ) : null}
              <Button
                type="submit"
                variant="secondary"
                disabled={gate.submitting || connectBusy || gate.status === 'checking'}
                className="pointer-coarse:h-11"
              >
                {gate.submitting ? <Spinner size={16} decorative className="mr-2" /> : null}
                {gate.submitting ? 'Verifying…' : 'Continue'}
              </Button>
            </form>
          </>
        )}
      </div>
    </div>
  )
}
