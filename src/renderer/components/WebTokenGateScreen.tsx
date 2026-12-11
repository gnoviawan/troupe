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

import { type FormEvent, useState } from 'react'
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
import { satisfyWebAuthWithConnect, submitWebAuthToken, useWebAuthGate } from '@/lib/web-auth-gate'

export function WebTokenGateScreen(): React.JSX.Element {
  const gate = useWebAuthGate()
  const [token, setToken] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [connectBusy, setConnectBusy] = useState(false)

  const handleConnectSignIn = async (): Promise<void> => {
    if (connectBusy || gate.submitting) return
    setConnectBusy(true)
    setError(null)
    try {
      const connectUrl = useTroupeConnectStore.getState().connectUrl
      const meta = await fetchConnectMeta(connectUrl).catch(() => null)
      if (meta?.devAuthEnabled) {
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
      if (typeof window !== 'undefined') {
        window.location.assign(buildGithubOAuthStartUrl(connectUrl))
      }
    } catch (err) {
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
      setConnectBusy(false)
    }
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
          <div className="flex flex-col gap-1">
            <span className="text-sm font-medium text-foreground">Sign in to Troupe Connect</span>
            <span className="text-xs text-muted-foreground">
              Open your linked computers and GitHub repositories without pasting a server token.
            </span>
          </div>
          <Button
            type="button"
            disabled={connectBusy || gate.submitting}
            onClick={() => {
              void handleConnectSignIn()
            }}
            className="w-full pointer-coarse:h-11"
          >
            {connectBusy ? <Spinner size={16} decorative className="mr-2" /> : null}
            {connectBusy ? 'Signing in…' : 'Sign in with GitHub'}
          </Button>
          {isHostedWebClient() && error ? (
            <p role="alert" className="text-xs text-destructive">
              {error}
            </p>
          ) : null}
        </div>

        {!isHostedWebClient() && (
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
