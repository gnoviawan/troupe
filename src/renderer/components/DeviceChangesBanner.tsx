import { useEffect } from 'react'
import { toast } from 'sonner'
import { DEVICE_TRUST_COPY, formatChangesApprovedToast } from '@/hooks/use-device-trust'
import {
  acknowledgeChangesApproved,
  formatApprovalCode,
  useDeviceChangesRequest
} from '@/lib/device-changes-request'

/**
 * THIS device's side of a request to make changes: a quiet status line while
 * it is view only for now, with the code the owner checks on the computer,
 * and a one-time toast once the owner approved it. Mounted in both renderer
 * roots; it renders nothing for devices that are not asking.
 */
export function DeviceChangesBanner(): React.JSX.Element | null {
  const request = useDeviceChangesRequest()

  useEffect(() => {
    if (request.status !== 'approved') return
    toast.success(formatChangesApprovedToast(request.hostName ?? 'this computer'))
    acknowledgeChangesApproved()
  }, [request.status, request.hostName])

  if (request.status !== 'requested') return null
  return (
    <div
      role="status"
      data-testid="device-changes-banner"
      className="pointer-events-none fixed inset-x-0 bottom-[max(0.75rem,env(safe-area-inset-bottom))] z-40 flex justify-center px-4"
    >
      <p className="pointer-events-auto flex max-w-full items-center gap-2 rounded-lg border border-border bg-popover px-3 py-1.5 text-xs text-muted-foreground shadow-sm">
        <span className="truncate">{DEVICE_TRUST_COPY.viewOnlyForNow}</span>
        {request.code ? (
          <span className="shrink-0 font-mono text-sm font-semibold tracking-wider tabular-nums text-foreground">
            {formatApprovalCode(request.code)}
          </span>
        ) : null}
      </p>
    </div>
  )
}
