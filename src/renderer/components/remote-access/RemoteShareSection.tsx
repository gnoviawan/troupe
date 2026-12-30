import { Lamp } from '@/components/settings/remote-access/parts'
import { REMOTE_ACCESS_COPY } from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Switch } from '@/components/ui/switch'
import type { AllowAccess } from '@/hooks/use-device-trust'
import {
  formatJoinCode,
  type JoinRequest,
  type ShareAction,
  type ShareLine
} from './remote-popover-model'

export interface RemoteShareSectionProps {
  line: ShareLine
  /** The Share switch, while this computer is shared through the account (desktop). */
  share: { on: boolean; disabled: boolean; onChange: (on: boolean) => void } | null
  requests: readonly JoinRequest[]
  busyDeviceIds: ReadonlySet<string>
  requestError: { deviceId: string; message: string } | null
  /** Full control is off the table under a view-only administrator policy. */
  fullControlAllowed: boolean
  actionDisabled: boolean
  showConnectDevice: boolean
  onAction: (action: ShareAction) => void
  onAllow: (deviceId: string, access: AllowAccess) => void
  onDeny: (deviceId: string) => void
  onConnectDevice: () => void
}

/** "{device} wants to join. It should show {code}." with the name and the code set apart. */
function RequestLine({ request }: { request: JoinRequest }): React.JSX.Element {
  return (
    <p className="text-sm leading-5 text-foreground">
      {REMOTE_ACCESS_COPY['request.line'].split(/(\{device\}|\{code\})/).map((part, i) =>
        part === '{device}' ? (
          <strong key={`d${i}`} className="font-semibold">
            {request.name}
          </strong>
        ) : part === '{code}' ? (
          <strong
            key={`c${i}`}
            data-testid={`remote-request-code-${request.deviceId}`}
            className="font-mono font-semibold tracking-wider tabular-nums"
          >
            {formatJoinCode(request.code)}
          </strong>
        ) : (
          part
        )
      )}
    </p>
  )
}

/** The popover's Share this computer section: one status line and its one action. */
export function RemoteShareSection(props: RemoteShareSectionProps): React.JSX.Element {
  const { line } = props
  return (
    <section
      aria-label={REMOTE_ACCESS_COPY['popover.share.heading']}
      className="flex flex-col gap-3 px-4 py-4"
    >
      <h3 className="text-xs font-medium text-muted-foreground">
        {REMOTE_ACCESS_COPY['popover.share.heading']}
      </h3>
      <div className="flex items-center justify-between gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <div className="flex items-center gap-2">
            <Lamp lamp={line.lamp} />
            <span role="status" className="min-w-0 text-sm font-semibold text-foreground">
              {line.title}
            </span>
          </div>
          {line.body && <p className="text-xs leading-4 text-muted-foreground">{line.body}</p>}
        </div>
        {props.share && (
          <Switch
            aria-label={REMOTE_ACCESS_COPY['popover.share.toggle']}
            checked={props.share.on}
            disabled={props.share.disabled}
            onCheckedChange={props.share.onChange}
          />
        )}
      </div>

      {line.action && (
        <Button
          type="button"
          size="sm"
          variant={line.action.kind === 'limit' ? 'secondary' : 'default'}
          className="w-full"
          disabled={props.actionDisabled}
          onClick={() => line.action && props.onAction(line.action.kind)}
        >
          {line.action.label}
        </Button>
      )}

      {props.requests.map((request) => {
        const busy = props.busyDeviceIds.has(request.deviceId)
        const error =
          props.requestError?.deviceId === request.deviceId ? props.requestError.message : null
        return (
          <div
            key={request.deviceId}
            data-testid={`remote-request-${request.deviceId}`}
            className="flex flex-col gap-2.5 rounded-lg border border-warning/30 bg-warning/10 p-3"
          >
            <RequestLine request={request} />
            <div className="flex items-center gap-2">
              <Button
                type="button"
                size="sm"
                className="flex-1"
                disabled={busy || !props.fullControlAllowed}
                onClick={() => props.onAllow(request.deviceId, 'full')}
              >
                {REMOTE_ACCESS_COPY['request.allowFull']}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="flex-1"
                disabled={busy}
                onClick={() => props.onAllow(request.deviceId, 'view')}
              >
                {REMOTE_ACCESS_COPY['request.allowView']}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => props.onDeny(request.deviceId)}
              >
                {REMOTE_ACCESS_COPY['request.deny']}
              </Button>
            </div>
            {error && (
              <p role="alert" className="text-xs text-destructive">
                {error}
              </p>
            )}
          </div>
        )
      })}

      {props.showConnectDevice && (
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="w-full"
          onClick={props.onConnectDevice}
        >
          {REMOTE_ACCESS_COPY['popover.connectDevice']}
        </Button>
      )}
    </section>
  )
}
