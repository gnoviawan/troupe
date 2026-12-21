import { useEffect, useState } from 'react'
import { SettingsDisclosure } from '@/components/settings/SettingsDisclosure'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'
import { effectiveHostWrites } from './effective-writes'
import { ConflictReason } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

const WRITES_SWITCH_ID = 'remote-access-device-writes-switch'

/**
 * "Let my devices make changes": the host-wide setting every remote device's
 * changes pass through (`allow_remote_writes`). A device's own Full control
 * does nothing while it is off, so it stays, in Advanced.
 */
export interface HostWritesRow {
  remotePolicy: ServerRemotePolicy
  /** The host's setting; `null` while unknown. */
  value: boolean | null
  saving: boolean
  error: string | null
  /** Why this client can't change it (a browser without host proof). */
  unavailableReason: string | null
  onChange: (allow: boolean) => void
}

function WritesRow(props: HostWritesRow): React.JSX.Element {
  const adminViewOnly = props.remotePolicy === 'view-only'
  // An administrator who set view only, or turned remote access off, decides this.
  const adminSet = adminViewOnly || props.remotePolicy === 'off'
  const on = effectiveHostWrites(props.remotePolicy, props.value) === true
  return (
    <div id={REMOTE_ACCESS_ANCHORS.deviceWrites} className="scroll-mt-4">
      <SettingsRow
        htmlFor={WRITES_SWITCH_ID}
        label={REMOTE_ACCESS_COPY['devices.writes']}
        description={REMOTE_ACCESS_COPY['devices.writes.description']}
        layout="inline"
        disabled={adminSet}
      >
        <Switch
          id={WRITES_SWITCH_ID}
          aria-describedby={settingsDescriptionId(WRITES_SWITCH_ID)}
          checked={on}
          disabled={
            adminSet ||
            Boolean(props.unavailableReason) ||
            props.remotePolicy === 'unresolved' ||
            props.value === null ||
            props.saving
          }
          onCheckedChange={props.onChange}
        />
      </SettingsRow>
      {(adminViewOnly || props.value === false || props.unavailableReason || props.error) && (
        <div className="-mt-2 flex flex-col gap-2 px-4 pb-3">
          {(adminViewOnly || props.value === false) && (
            <ConflictReason
              reason={
                adminViewOnly
                  ? REMOTE_ACCESS_COPY['devices.writes.adminViewOnly']
                  : REMOTE_ACCESS_COPY['devices.writes.offCaption']
              }
            />
          )}
          {props.unavailableReason && !adminViewOnly && (
            <ConflictReason reason={props.unavailableReason} />
          )}
          {props.error && (
            <SettingsNotice tone="danger" role="alert">
              {props.error}
            </SettingsNotice>
          )}
        </div>
      )}
    </div>
  )
}

export interface AdvancedGroupProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Web address, Same Wi-Fi and End-to-end encrypted only (or why they're off). */
  connection: React.ReactNode
  writes: HostWritesRow
  name: string
  signedIn: boolean
  busy: boolean
  connectUrl: string
  savingConnectUrl: boolean
  onSaveConnectUrl: (url: string) => void
  onTokenSignIn: (token: string) => void
  /** `null` until the host reports its folder. */
  workspaceRoot: string | null
  onSaveWorkspaceRoot: (path: string) => void
}

function FieldRow({
  id,
  inputId,
  label,
  description,
  children
}: {
  id: string
  inputId: string
  label: string
  description: string
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div id={id} data-settings-row="" className="flex scroll-mt-4 flex-col gap-2 px-4 py-3">
      <div>
        <label htmlFor={inputId} className="text-xs font-medium leading-4 text-foreground">
          {label}
        </label>
        <p className="mt-0.5 text-xs leading-4 text-muted-foreground">{description}</p>
      </div>
      <div className="flex items-center gap-2">{children}</div>
    </div>
  )
}

/**
 * Advanced, collapsed (build contract 2026-12-18): how devices connect, your
 * own Troupe Connect server, token sign-in, the downloads folder and the host
 * write level, then a note on when to change them.
 */
export function AdvancedGroup(props: AdvancedGroupProps): React.JSX.Element {
  const [url, setUrl] = useState(props.connectUrl)
  const [token, setToken] = useState('')
  const [folder, setFolder] = useState(props.workspaceRoot ?? '')
  useEffect(() => setUrl(props.connectUrl), [props.connectUrl])
  useEffect(() => {
    if (props.workspaceRoot !== null) setFolder(props.workspaceRoot)
  }, [props.workspaceRoot])

  return (
    <SettingsDisclosure
      id={REMOTE_ACCESS_ANCHORS.advanced}
      layout="stacked"
      title={REMOTE_ACCESS_COPY['advanced.title']}
      summary={REMOTE_ACCESS_COPY['advanced.summary']}
      open={props.open}
      onOpenChange={props.onOpenChange}
    >
      {props.connection}
      <FieldRow
        id={REMOTE_ACCESS_ANCHORS.serverUrl}
        inputId="remote-access-server-url-input"
        label={REMOTE_ACCESS_COPY['advanced.serverUrl']}
        description={REMOTE_ACCESS_COPY['advanced.serverUrl.description']}
      >
        <Input
          id="remote-access-server-url-input"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          className="h-7 font-mono text-xs"
        />
        <Button
          type="button"
          variant="secondary"
          size="xs"
          disabled={props.savingConnectUrl || url.trim() === props.connectUrl}
          onClick={() => props.onSaveConnectUrl(url)}
        >
          {REMOTE_ACCESS_COPY['advanced.save']}
        </Button>
      </FieldRow>
      {!props.signedIn && (
        <FieldRow
          id={REMOTE_ACCESS_ANCHORS.tokenSignIn}
          inputId="remote-access-token-input"
          label={REMOTE_ACCESS_COPY['advanced.token']}
          description={REMOTE_ACCESS_COPY['advanced.token.description']}
        >
          <Input
            id="remote-access-token-input"
            type="password"
            value={token}
            placeholder="ghp_..."
            onChange={(e) => setToken(e.target.value)}
            className="h-7 font-mono text-xs"
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            disabled={!token.trim() || props.busy || props.savingConnectUrl}
            onClick={() => {
              const value = token.trim()
              setToken('')
              props.onTokenSignIn(value)
            }}
          >
            {REMOTE_ACCESS_COPY['advanced.token.action']}
          </Button>
        </FieldRow>
      )}
      {props.workspaceRoot !== null && (
        <FieldRow
          id={REMOTE_ACCESS_ANCHORS.workspaceFolder}
          inputId="remote-access-workspace-input"
          label={REMOTE_ACCESS_COPY['advanced.workspace']}
          description={fillCopy('advanced.workspace.description', { name: props.name })}
        >
          <Input
            id="remote-access-workspace-input"
            value={folder}
            onChange={(e) => setFolder(e.target.value)}
            className="h-7 font-mono text-xs"
          />
          <Button
            type="button"
            variant="secondary"
            size="xs"
            disabled={!folder.trim() || folder.trim() === props.workspaceRoot}
            onClick={() => props.onSaveWorkspaceRoot(folder.trim())}
          >
            {REMOTE_ACCESS_COPY['advanced.save']}
          </Button>
        </FieldRow>
      )}
      <WritesRow {...props.writes} />
      <p className="px-4 py-3 text-xs leading-4 text-muted-foreground">
        {REMOTE_ACCESS_COPY['advanced.connection.note']}
      </p>
    </SettingsDisclosure>
  )
}

export { WRITES_SWITCH_ID }
