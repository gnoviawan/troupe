import { useState } from 'react'
import { ShieldAlert } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { DEVICE_TRUST_COPY } from '@/hooks/device-trust-helpers'
import { retryWebAuthGate, useWebAuthGate } from '@/lib/web-auth-gate'

/**
 * Full-screen gate shown on web clients when administrator policy turns remote
 * access off (`REMOTE_POLICY_OFF`). Mirrors `DevicePendingScreen` and
 * `WebTokenGateScreen` viewport/safe-area geometry and offers an explicit retry
 * that re-probes the server once the administrator restores access.
 */
export function RemotePolicyOffScreen(): React.JSX.Element {
  const gate = useWebAuthGate()
  const [error, setError] = useState<string | null>(null)

  const handleRetry = async (): Promise<void> => {
    if (gate.submitting) return
    setError(null)
    const outcome = await retryWebAuthGate()
    if (outcome === 'error') {
      setError('Could not reach the server. Try again.')
    }
  }

  return (
    <div className="fixed inset-0 flex flex-col items-center overflow-y-auto overscroll-contain bg-background px-6 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))]">
      <div
        className="my-auto flex w-full max-w-sm flex-col items-center gap-4 text-center"
        role="alert"
      >
        <span
          aria-hidden="true"
          className="flex size-12 items-center justify-center rounded-full bg-destructive/10 text-destructive"
        >
          <ShieldAlert size={24} />
        </span>
        <div className="flex flex-col gap-1.5">
          <h1 className="text-lg font-semibold text-foreground">{DEVICE_TRUST_COPY.adminOff}</h1>
          <p className="text-sm text-muted-foreground">
            Remote access to this server is disabled by administrator policy. Try again once access
            is restored.
          </p>
        </div>
        {error ? (
          <p role="alert" className="text-xs text-destructive">
            {error}
          </p>
        ) : null}
        <Button
          type="button"
          variant="default"
          size="sm"
          disabled={gate.submitting}
          onClick={() => void handleRetry()}
          className="w-full pointer-coarse:h-11"
        >
          {gate.submitting ? <Spinner size={16} decorative className="mr-2" /> : null}
          {gate.submitting ? 'Checking…' : 'Try again'}
        </Button>
      </div>
    </div>
  )
}
