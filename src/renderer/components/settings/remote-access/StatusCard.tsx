import {
  type RemoteAccessLamp,
  remoteAccessStatus,
  remoteAccessStatusLamp
} from '@shared/remote-access/status'
import { Lock, QrCode } from '@/components/icons'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { Button } from '@/components/ui/button'
import { InlineLink, Lamp, Tag } from './parts'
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

interface StatusCardProps extends StatusCardInput {
  name: string
  e2eeOnly: boolean
  limit: { n: number; max: number } | null
  busy?: boolean
  onSetUp: () => void
  onSignIn: () => void
  /** Links this computer to Connect again, as Reachable off and on does. */
  onLinkAgain: () => void
  onOpenOnAnotherDevice: () => void
  onFocus: (anchorId: string) => void
}

/**
 * Section 1 of Remote access: one sentence of status and the one next action.
 * It holds the page's only `default` button (D12).
 */
export function StatusCard(props: StatusCardProps): React.JSX.Element {
  const state = statusCardState(props)
  const lamp = statusCardLamp(props)
  const name = props.name
  const vars = { name, url: props.webUrl ?? '', n: props.limit?.n ?? 0, max: props.limit?.max ?? 0 }

  const openButton = (
    <Button type="button" variant="secondary" size="xs" onClick={props.onOpenOnAnotherDevice}>
      <QrCode size={12} aria-hidden="true" />
      {REMOTE_ACCESS_COPY['status.openOnAnotherDevice']}
    </Button>
  )

  let title: string
  let body: React.ReactNode
  let action: React.ReactNode = null
  switch (state) {
    case 'not-set-up':
      title = REMOTE_ACCESS_COPY['status.notSetUp.title']
      body = REMOTE_ACCESS_COPY['status.notSetUp.body']
      action = (
        <Button type="button" size="xs" disabled={props.busy} onClick={props.onSetUp}>
          {REMOTE_ACCESS_COPY['status.notSetUp.action']}
        </Button>
      )
      break
    case 'connecting':
      title = fillCopy('status.connecting.title', vars)
      body = REMOTE_ACCESS_COPY['status.connecting.body']
      break
    case 'online':
      title = fillCopy('status.online.title', vars)
      body = REMOTE_ACCESS_COPY['status.online.body']
      action = openButton
      break
    case 'online-view-only':
      title = fillCopy('status.online.title', vars)
      body = (
        <>
          {REMOTE_ACCESS_COPY['status.onlineViewOnly.body']}{' '}
          <InlineLink onClick={() => props.onFocus(REMOTE_ACCESS_ANCHORS.deviceWrites)}>
            {REMOTE_ACCESS_COPY['status.onlineViewOnly.link']}
          </InlineLink>
        </>
      )
      action = openButton
      break
    case 'online-changes':
      title = fillCopy('status.online.title', vars)
      body = REMOTE_ACCESS_COPY['status.onlineChanges.body']
      action = openButton
      break
    case 'online-web-only':
      title = fillCopy('status.online.title', vars)
      body = fillCopy('status.onlineWebOnly.body', vars)
      action = openButton
      break
    case 'signed-out':
      title = fillCopy('status.signedOut.title', vars)
      body = REMOTE_ACCESS_COPY['status.signedOut.body']
      action = (
        <Button type="button" size="xs" disabled={props.busy} onClick={props.onSignIn}>
          {REMOTE_ACCESS_COPY['status.signedOut.action']}
        </Button>
      )
      break
    case 'link-lost':
      title = fillCopy('status.linkLost.title', vars)
      body = REMOTE_ACCESS_COPY['status.linkLost.body']
      action = (
        <Button type="button" size="xs" disabled={props.busy} onClick={props.onLinkAgain}>
          {REMOTE_ACCESS_COPY['status.linkLost.action']}
        </Button>
      )
      break
    case 'limit':
      title = fillCopy('status.limit.title', vars)
      body = (
        <>
          {fillCopy('status.limit.body', vars)}{' '}
          <InlineLink onClick={() => props.onFocus(REMOTE_ACCESS_ANCHORS.computers)}>
            {REMOTE_ACCESS_COPY['status.limit.link']}
          </InlineLink>
        </>
      )
      break
    case 'admin-off':
      title = REMOTE_ACCESS_COPY['status.adminOff.title']
      body = REMOTE_ACCESS_COPY['status.adminOff.body']
      break
  }

  return (
    <SettingsCard id={REMOTE_ACCESS_ANCHORS.status} data-state={state}>
      <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <div className="flex flex-wrap items-center gap-2">
            <Lamp lamp={lamp} />
            <span role="status" className="text-sm font-medium text-foreground">
              {title}
            </span>
            {props.e2eeOnly && state.startsWith('online') && (
              <Tag>
                <Lock size={11} aria-hidden="true" className="mr-1" />
                {REMOTE_ACCESS_COPY['connection.e2ee']}
              </Tag>
            )}
          </div>
          <span className="text-xs text-muted-foreground">{body}</span>
        </div>
        {action}
      </div>
    </SettingsCard>
  )
}
