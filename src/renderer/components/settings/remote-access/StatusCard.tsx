import {
  type RemoteAccessLamp,
  remoteAccessStatus,
  remoteAccessStatusLamp
} from '@shared/remote-access/status'
import { QrCode } from '@/components/icons'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { Button } from '@/components/ui/button'
import { Switch } from '@/components/ui/switch'
import { Lamp } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

export type StatusCardState =
  | 'not-set-up'
  | 'connecting'
  | 'online'
  | 'online-view-only'
  | 'online-changes'
  | 'online-web-only'
  | 'signed-out'
  | 'link-lost'
  | 'limit'
  | 'admin-off'

export interface StatusCardInput {
  adminOff: boolean
  signedIn: boolean
  linked: boolean
  relayConnected: boolean
  /** Linked, but Troupe Connect no longer has a record of this computer. */
  linkLost: boolean
  /** The account is at its computer limit and this computer is not linked. */
  limitReached: boolean
  /** A web address that opens this computer right now, if any. */
  webUrl: string | null
  /** Whether devices may make changes ({@link effectiveHostWrites}); `null` unknown. */
  hostWrites: boolean | null
}

/** The status card's state (spec section 2.3, Section 1). */
export function statusCardState(input: StatusCardInput): StatusCardState {
  if (input.adminOff) return 'admin-off'
  if (input.linked && !input.signedIn) return 'signed-out'
  if (input.linked && input.linkLost) return 'link-lost'
  if (!input.linked && input.signedIn && input.limitReached) return 'limit'
  if (input.linked) {
    if (!input.relayConnected) return 'connecting'
    if (input.hostWrites === null) return 'online'
    return input.hostWrites ? 'online-changes' : 'online-view-only'
  }
  if (input.webUrl) return 'online-web-only'
  return 'not-set-up'
}

/** The card's lamp, from the shared status vocabulary. */
export function statusCardLamp(input: StatusCardInput): RemoteAccessLamp {
  const state = statusCardState(input)
  return remoteAccessStatusLamp(
    remoteAccessStatus({
      isThisComputer: true,
      adminOff: input.adminOff,
      linked: input.linked,
      online: (input.linked && input.relayConnected) || Boolean(input.webUrl),
      directRoute: Boolean(input.webUrl),
      needsYou: state === 'signed-out' || state === 'limit',
      linkLost: state === 'link-lost'
    })
  )
}

/** "Your devices open it at {app}." alone, while new devices don't ask first. */
export function sharedBody(app: string, askFirst: boolean): string {
  const body = fillCopy('hero.shared.body', { app })
  if (askFirst) return body
  const end = body.indexOf('. ')
  return end < 0 ? body : body.slice(0, end + 1)
}

interface StatusCardProps extends StatusCardInput {
  name: string
  /** The Troupe web app's address without its scheme, e.g. `app.usetroupe.dev`. */
  app: string
  /** "Ask before a new device joins" is on; `null` while unknown. */
  askFirst: boolean | null
  limit: { n: number; max: number } | null
  busy?: boolean
  /** The Share switch: linking or unlinking is out. */
  linking: boolean
  /** The host's state is known, so the Share switch can act. */
  shareReady: boolean
  /** This client holds a Troupe account session (the card's `signedIn` is true on web). */
  accountSignedIn: boolean
  onSetUp: () => void
  onSignIn: () => void
  /** Links this computer to the account again. */
  onLinkAgain: () => void
  onShareChange: (shared: boolean) => void
  onConnectDevice: () => void
  onFocus: (anchorId: string) => void
}

const SHARE_SWITCH_ID = 'remote-access-share-switch'

/**
 * The hero (build contract status table): this computer's status in one line,
 * a line under it, and its one action. Shared, it offers Connect a device and
 * the Share switch. It holds the page's only `default` button (D12).
 */
export function StatusCard(props: StatusCardProps): React.JSX.Element {
  const state = statusCardState(props)
  const lamp = statusCardLamp(props)
  const vars = { name: props.name, n: props.limit?.n ?? 0, max: props.limit?.max ?? 0 }
  const shares = props.accountSignedIn || props.linked

  const button = (label: string, onClick: () => void, id?: string): React.JSX.Element => (
    <Button
      type="button"
      size="sm"
      id={id}
      disabled={props.busy}
      className="pointer-coarse:min-h-11"
      onClick={onClick}
    >
      {label}
    </Button>
  )
  const share = (
    <div
      id={REMOTE_ACCESS_ANCHORS.reachable}
      className="flex scroll-mt-4 items-center gap-2 rounded-lg px-1.5 py-1"
    >
      <label htmlFor={SHARE_SWITCH_ID} className="text-xs font-medium text-foreground">
        {REMOTE_ACCESS_COPY['popover.share.toggle']}
      </label>
      <Switch
        id={SHARE_SWITCH_ID}
        checked={props.linked}
        disabled={
          props.linking ||
          !props.shareReady ||
          (!props.linked && (props.limitReached || !props.accountSignedIn))
        }
        onCheckedChange={props.onShareChange}
      />
    </div>
  )
  const connect = (
    <Button
      type="button"
      size="sm"
      id={REMOTE_ACCESS_ANCHORS.addDevice}
      className="pointer-coarse:min-h-11"
      onClick={props.onConnectDevice}
    >
      <QrCode size={12} aria-hidden="true" />
      {REMOTE_ACCESS_COPY['popover.connectDevice']}
    </Button>
  )

  let title: string
  let body: string | null = null
  let actions: React.ReactNode = null
  switch (state) {
    case 'admin-off':
      title = REMOTE_ACCESS_COPY['status.adminOff.title']
      body = REMOTE_ACCESS_COPY['status.adminOff.action']
      break
    case 'signed-out':
      title = REMOTE_ACCESS_COPY['status.signedOut.title']
      actions = button(REMOTE_ACCESS_COPY['status.signedOut.action'], props.onSignIn)
      break
    case 'link-lost':
      title = fillCopy('status.linkLost.title', vars)
      body = REMOTE_ACCESS_COPY['status.linkLost.body']
      actions = button(REMOTE_ACCESS_COPY['status.linkLost.action'], props.onLinkAgain)
      break
    case 'limit':
      title = fillCopy('status.limit.title', vars)
      actions = (
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="pointer-coarse:min-h-11"
          onClick={() => props.onFocus(REMOTE_ACCESS_ANCHORS.computers)}
        >
          {REMOTE_ACCESS_COPY['status.limit.action']}
        </Button>
      )
      break
    case 'not-set-up':
      title = REMOTE_ACCESS_COPY['status.notSetUp.title']
      body = fillCopy('popover.share.off.body', vars)
      // Set up stands in for the Share switch a "Change" link points at.
      actions = button(
        REMOTE_ACCESS_COPY['popover.share.off.action'],
        props.onSetUp,
        REMOTE_ACCESS_ANCHORS.reachable
      )
      break
    case 'connecting':
      title = fillCopy('status.connecting.title', vars)
      body = REMOTE_ACCESS_COPY['status.connecting.body']
      actions = shares && share
      break
    case 'online-web-only':
      title = fillCopy('popover.share.online.title', vars)
      body = fillCopy('status.onlineWebOnly.body', { url: props.webUrl ?? '' })
      actions = (
        <>
          {connect}
          {shares && share}
        </>
      )
      break
    default:
      title = fillCopy('popover.share.online.title', vars)
      body = sharedBody(props.app, props.askFirst === true)
      actions = (
        <>
          {connect}
          {shares && share}
        </>
      )
  }

  return (
    <SettingsCard id={REMOTE_ACCESS_ANCHORS.status} data-state={state}>
      <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
        <div className="flex min-w-0 flex-1 basis-64 flex-col gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <Lamp lamp={lamp} />
            <span role="status" className="text-sm font-medium text-foreground">
              {title}
            </span>
          </div>
          {body && <span className="text-xs text-muted-foreground">{body}</span>}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-3">{actions}</div>}
      </div>
    </SettingsCard>
  )
}
