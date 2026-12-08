import { ShieldAlert } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { DEVICE_TRUST_COPY, useDevicePendingState } from '@/hooks/use-device-trust'
import type { AcpTransport } from '@/lib/acp-transport'

export interface DevicePendingScreenProps {
  /** Injectable transport override for tests. */
  transport?: Partial<AcpTransport>
  /** Optional callback after the user chooses "Pair again" from the rejected state. */
  onPairAgain?: () => void
}

/**
 * Full-screen approval gate for THIS browser when enrolled as a pending device
 * or rejected by a trusted operator. Mirrors `WebTokenGateScreen`'s viewport
 * and safe-area geometry so phones and desktop browsers stay centered and
 * scrollable.
 */
export function DevicePendingScreen({
  transport,
  onPairAgain
}: DevicePendingScreenProps = {}): React.JSX.Element {
  const { status, approvalCode, cancelling, actionError, cancel, pairAgain } =
    useDevicePendingState({
      transport,
      onPairAgain
    })

  if (status === 'rejected') {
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
            <h1 className="text-lg font-semibold text-foreground">
              {DEVICE_TRUST_COPY.rejectedTitle}
            </h1>
            <p className="text-sm text-muted-foreground">{DEVICE_TRUST_COPY.rejectedDescription}</p>
          </div>
          {actionError ? (
            <p role="alert" className="text-xs text-destructive">
              {actionError}
            </p>
          ) : null}
          <Button
            type="button"
            variant="default"
            size="sm"
            disabled={cancelling}
            onClick={() => void pairAgain()}
            className="w-full pointer-coarse:h-11"
          >
            {cancelling ? 'Clearing…' : 'Pair again'}
          </Button>
        </div>
      </div>
    )
  }

  return (
    <div className="fixed inset-0 flex flex-col items-center overflow-y-auto overscroll-contain bg-background px-6 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))]">
      <div className="my-auto flex w-full max-w-sm flex-col items-center gap-5 text-center">
        <div
          role="status"
          aria-live="polite"
          className="flex w-full flex-col items-center gap-5 text-center"
        >
          <Spinner size={24} decorative />
          <div className="flex flex-col gap-1.5">
            <h1 className="text-lg font-semibold text-foreground">
              {DEVICE_TRUST_COPY.waitingTitle}
            </h1>
            <p className="text-sm text-muted-foreground">{DEVICE_TRUST_COPY.waitingDescription}</p>
          </div>
          {approvalCode ? (
            <div className="w-full rounded-lg border border-border bg-card px-5 py-4">
              <p className="text-xs font-medium text-muted-foreground">Approval code</p>
              <p
                data-testid="device-approval-code"
                className="mt-1 font-mono text-2xl font-semibold tracking-widest tabular-nums text-foreground"
              >
                {approvalCode}
              </p>
            </div>
          ) : null}
        </div>
        {actionError ? (
          <p role="alert" className="text-xs text-destructive">
            {actionError}
          </p>
        ) : null}
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={cancelling}
          onClick={() => void cancel()}
          className="w-full pointer-coarse:h-11"
        >
          {cancelling ? 'Cancelling…' : 'Cancel'}
        </Button>
      </div>
    </div>
  )
}
