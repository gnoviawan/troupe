import { useState } from 'react'
import { Github } from '@/components/icons'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Spinner } from '@/components/ui/spinner'
import { ContinueToGithub } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

export type AccountState = 'signed-out' | 'signing-in' | 'signed-in' | 'error'

export interface AccountGroupProps {
  state: AccountState
  login: string | null
  /** "Free · 2 of 3 computers", from `planSummaryLabel`. */
  planSummary: string | null
  maxHosts: number
  busy: boolean
  /** The host is saving a new Connect server; sign-in waits for it. */
  savingConnectUrl?: boolean
  /** Local preview sign-in (Connect dev auth): the username field. */
  devAuthEnabled?: boolean
  devLogin?: string
  onDevLoginChange?: (login: string) => void
  /** Web poll sign-in whose tab was blocked: the GitHub start URL to open on a tap. */
  continueUrl?: string | null
  onSignIn: () => void
  onCancelSignIn: () => void
  onSignOut: () => void
}

/** Remote access > Account: the GitHub account behind your Troupe account. */
export function AccountGroup(props: AccountGroupProps): React.JSX.Element {
  const signInButton = (
    <Button
      type="button"
      variant="secondary"
      size="xs"
      disabled={props.busy}
      onClick={props.onSignIn}
    >
      <Github size={12} aria-hidden="true" />
      {REMOTE_ACCESS_COPY['account.signIn']}
    </Button>
  )
  return (
    <SettingsGroup layout="stacked" title={REMOTE_ACCESS_COPY['account.title']}>
      <SettingsCard id={REMOTE_ACCESS_ANCHORS.account} data-state={props.state}>
        {props.state === 'signed-in' ? (
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
            <div className="flex min-w-0 flex-col gap-0.5">
              <span className="flex items-center gap-1.5 text-sm font-medium text-foreground">
                <Github size={13} aria-hidden="true" className="text-muted-foreground" />
                {fillCopy('account.login', { login: props.login ?? 'github' })}
              </span>
              {props.planSummary && (
                <span className="text-xs text-muted-foreground">{props.planSummary}</span>
              )}
            </div>
            <Button
              type="button"
              variant="ghost"
              size="xs"
              disabled={props.busy}
              onClick={props.onSignOut}
            >
              {REMOTE_ACCESS_COPY['account.signOut']}
            </Button>
          </div>
        ) : props.state === 'signing-in' ? (
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
            <span className="flex items-center gap-2 text-sm text-foreground">
              <Spinner size={12} decorative />
              {REMOTE_ACCESS_COPY['account.signingIn']}
            </span>
            <span className="flex items-center gap-2">
              <ContinueToGithub url={props.continueUrl ?? null} />
              <Button type="button" variant="ghost" size="xs" onClick={props.onCancelSignIn}>
                {REMOTE_ACCESS_COPY['account.cancel']}
              </Button>
            </span>
          </div>
        ) : (
          <div className="flex flex-col gap-2.5 px-4 py-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 flex-col gap-0.5">
                <span className="text-sm font-medium text-foreground">
                  {REMOTE_ACCESS_COPY['account.signIn']}
                </span>
                <span className="text-xs text-muted-foreground">
                  {fillCopy('account.signIn.description', { max: props.maxHosts })}
                </span>
              </div>
              {signInButton}
            </div>
            {props.savingConnectUrl && (
              <span className="text-xs text-muted-foreground" role="status">
                Saving the Troupe Connect server on this computer…
              </span>
            )}
            {props.devAuthEnabled && (
              <div className="flex items-center gap-2 border-t-[0.5px] border-border pt-2.5">
                <span className="text-xs text-muted-foreground">Local preview username</span>
                <Input
                  value={props.devLogin ?? ''}
                  onChange={(e) => props.onDevLoginChange?.(e.target.value)}
                  aria-label="Local preview GitHub username"
                  className="h-7 max-w-[180px] text-xs"
                />
              </div>
            )}
          </div>
        )}
      </SettingsCard>
      {props.state === 'error' && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            <Button type="button" variant="secondary" size="xs" onClick={props.onSignIn}>
              {REMOTE_ACCESS_COPY['account.tryAgain']}
            </Button>
          }
        >
          {REMOTE_ACCESS_COPY['account.error']}
        </SettingsNotice>
      )}
    </SettingsGroup>
  )
}

/**
 * The account row's state. A sign-in this page started shows "Finish signing
 * in in your browser…" while it runs, and "Couldn't sign in" if it ends with
 * an error and no session.
 */
export function useAccountState(input: {
  signedIn: boolean
  loading: boolean
  hasError: boolean
}): { state: AccountState; startSignIn: () => void; stopSignIn: () => void } {
  const [attempted, setAttempted] = useState(false)
  let state: AccountState
  if (input.signedIn) state = 'signed-in'
  else if (attempted && input.loading) state = 'signing-in'
  else if (attempted && input.hasError) state = 'error'
  else state = 'signed-out'
  return {
    state,
    startSignIn: () => setAttempted(true),
    stopSignIn: () => setAttempted(false)
  }
}
