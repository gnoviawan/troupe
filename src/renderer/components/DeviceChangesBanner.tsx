import { useEffect } from 'react'
import { toast } from 'sonner'
import { CopyWithCode } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import {
  DEVICE_TRUST_COPY,
  formatChangesApprovedToast,
  formatChangesStatusLine
} from '@/hooks/use-device-trust'
import {
  acknowledgeChangesApproved,
  askToMakeChanges,
  canAskAgain,
  formatApprovalCode,
  useDeviceChangesRequest
} from '@/lib/device-changes-request'

/**
 * THIS device's side of a request to make changes, for a view-only device
 * that opened this computer through Troupe Connect: a quiet status line with
 * **Make changes** while it has no open request, "Asking…", the code the owner
 * checks on the computer while the request is open, why the computer said no
 * for now, and a one-time toast once the owner approved it. Mounted in both
 * renderer roots; it renders nothing for other devices.
 */
export function DeviceChangesBanner(): React.JSX.Element | null {
  const request = useDeviceChangesRequest()

  useEffect(() => {
    if (request.status !== 'approved') return
    toast.success(formatChangesApprovedToast(request.hostName ?? DEVICE_TRUST_COPY.thisComputer))
    acknowledgeChangesApproved()
  }, [request.status, request.hostName])

  if (request.status === 'none' || request.status === 'approved') return null
  const code = request.status === 'requested' ? request.code : null
  const offerAsk =
    request.status === 'available' || (request.status === 'refused' && canAskAgain(request.refusal))
  return (
    <div
      role="status"
      data-testid="device-changes-banner"
      className="pointer-events-none fixed inset-x-0 bottom-[max(0.75rem,env(safe-area-inset-bottom))] z-40 flex justify-center px-4"
    >
      <div className="pointer-events-auto flex max-w-full flex-col gap-1 rounded-lg border border-border bg-popover px-3 py-1.5 text-xs text-muted-foreground shadow-sm">
        <div className="flex max-w-full items-center gap-2">
          {request.status === 'asking' ? <Spinner size={12} decorative /> : null}
          <span className="min-w-0">
            {request.status === 'requested'
              ? REMOTE_ACCESS_COPY['banner.viewOnly.requested']
              : formatChangesStatusLine(request.status, request.refusal, request.hostName)}
          </span>
          {code ? (
            <span className="shrink-0 font-mono text-sm font-semibold tracking-wider tabular-nums text-foreground">
              {formatApprovalCode(code)}
            </span>
          ) : null}
          {offerAsk ? (
            <Button
              variant="secondary"
              size="xs"
              className="shrink-0"
              data-testid="device-changes-ask"
              onClick={() => void askToMakeChanges()}
            >
              {DEVICE_TRUST_COPY.makeChanges}
            </Button>
          ) : null}
        </div>
        {code ? (
          <p data-testid="device-changes-headless" className="leading-5">
            <CopyWithCode text={fillCopy('banner.viewOnly.headless', { code })} />
          </p>
        ) : null}
      </div>
    </div>
  )
}
