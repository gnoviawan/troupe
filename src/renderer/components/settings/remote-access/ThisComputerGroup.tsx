import { remoteAccessStatus, remoteAccessStatusWord } from '@shared/remote-access/status'
import { useEffect, useState } from 'react'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { InlineLink, Lamp } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

export interface ThisComputerGroupProps {
  name: string
  signedIn: boolean
  linked: boolean
  relayConnected: boolean
  /** Linked, but Troupe Connect no longer has a record of this computer. */
  linkLost?: boolean
  adminOff: boolean
  /** Set while the account is at its computer limit and this one isn't linked. */
  limit: { n: number; max: number } | null
  /** A web address or LAN URL that also reaches this computer. */
  webUrl: string | null
  lanReachable: boolean
  linking: boolean
  saving: boolean
  onRename: (name: string) => Promise<void>
  onReachableChange: (reachable: boolean) => void
  onSignIn: () => void
  onFocus: (anchorId: string) => void
}

const NAME_INPUT_ID = 'remote-access-name-input'
const REACHABLE_SWITCH_ID = 'remote-access-reachable-switch'

/** The "Reached through …" line under the switch (spec 5.2: the route, not the status). */
export function routeDetail(webUrl: string | null, lan: boolean): string {
  if (webUrl) return fillCopy('thisComputer.route.url', { url: webUrl })
  if (lan) return REMOTE_ACCESS_COPY['thisComputer.route.lan']
  return REMOTE_ACCESS_COPY['thisComputer.route.connect']
}

/** Section 3 of Remote access: this computer's one name, and its Connect link. */
export function ThisComputerGroup(props: ThisComputerGroupProps): React.JSX.Element {
  const [draft, setDraft] = useState(props.name)
  useEffect(() => setDraft(props.name), [props.name])
  const trimmed = draft.trim()
  const changed = trimmed.length > 0 && trimmed !== props.name

  const status = remoteAccessStatus({
    isThisComputer: true,
    adminOff: props.adminOff,
    linked: props.linked,
    online: props.linked && props.relayConnected,
    directRoute: false,
    needsYou: false,
    linkLost: props.linked && props.linkLost === true
  })
  const limitReached = props.limit !== null && !props.linked
  const reachableDisabled =
    props.adminOff || props.linking || (!props.signedIn && !props.linked) || limitReached

  let reachableDescription: React.ReactNode = fillCopy('thisComputer.reachable.on', {
    name: props.name
  })
  if (!props.signedIn && !props.linked) {
    reachableDescription = (
      <>
        {REMOTE_ACCESS_COPY['thisComputer.reachable.signedOut']}{' '}
        <InlineLink onClick={props.onSignIn}>
          {REMOTE_ACCESS_COPY['thisComputer.reachable.signIn']}
        </InlineLink>
      </>
    )
  }

  return (
    <SettingsGroup layout="stacked" title={REMOTE_ACCESS_COPY['thisComputer.title']}>
      <SettingsCard id={REMOTE_ACCESS_ANCHORS.thisComputer}>
        <SettingsRow
          id={REMOTE_ACCESS_ANCHORS.name}
          htmlFor={NAME_INPUT_ID}
          label={REMOTE_ACCESS_COPY['thisComputer.name']}
          description={REMOTE_ACCESS_COPY['thisComputer.name.description']}
        >
          <form
            className="flex items-center gap-2"
            onSubmit={(event) => {
              event.preventDefault()
              if (changed) void props.onRename(trimmed)
            }}
          >
            <Input
              id={NAME_INPUT_ID}
              value={draft}
              maxLength={64}
              disabled={props.saving}
              aria-describedby={settingsDescriptionId(NAME_INPUT_ID)}
              onChange={(event) => setDraft(event.target.value)}
              className="h-7 w-56 text-xs"
            />
            {changed && (
              <Button type="submit" variant="secondary" size="xs" disabled={props.saving}>
                {REMOTE_ACCESS_COPY['thisComputer.save']}
              </Button>
            )}
          </form>
        </SettingsRow>
        <div
          id={REMOTE_ACCESS_ANCHORS.reachable}
          data-settings-row=""
          className="flex scroll-mt-4 items-center gap-6 px-4 py-3"
        >
          <div className="min-w-0 flex-1">
            <label
              htmlFor={REACHABLE_SWITCH_ID}
              className={
                reachableDisabled
                  ? 'text-xs font-medium leading-4 text-muted-foreground'
                  : 'text-xs font-medium leading-4 text-foreground'
              }
            >
              {REMOTE_ACCESS_COPY['thisComputer.reachable']}
            </label>
            <p
              id={settingsDescriptionId(REACHABLE_SWITCH_ID)}
              className="mt-0.5 text-xs leading-4 text-muted-foreground"
            >
              {reachableDescription}
            </p>
            {props.linked && (
              <p
                data-testid="this-computer-status"
                className="mt-1.5 flex items-center gap-1.5 text-xs leading-4 text-muted-foreground"
              >
                <Lamp lamp={status === 'online' ? 'connection' : 'spinner'} />
                {remoteAccessStatusWord(status)}
                {status === 'online' && ` · ${routeDetail(props.webUrl, props.lanReachable)}`}
              </p>
            )}
          </div>
          <Switch
            id={REACHABLE_SWITCH_ID}
            aria-describedby={settingsDescriptionId(REACHABLE_SWITCH_ID)}
            checked={props.linked}
            disabled={reachableDisabled}
            onCheckedChange={props.onReachableChange}
          />
        </div>
      </SettingsCard>
      {limitReached && props.limit && (
        <SettingsNotice
          tone="warning"
          action={
            <InlineLink onClick={() => props.onFocus(REMOTE_ACCESS_ANCHORS.computers)}>
              {REMOTE_ACCESS_COPY['status.limit.link']}
            </InlineLink>
          }
        >
          {fillCopy('thisComputer.reachable.limit', props.limit)}
        </SettingsNotice>
      )}
    </SettingsGroup>
  )
}

export { REACHABLE_SWITCH_ID }
