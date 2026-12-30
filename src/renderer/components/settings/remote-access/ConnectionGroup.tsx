import type { ConnectTunnelChoice, TunnelMode } from '@shared/types/ipc.types'
import { useEffect, useRef, useState } from 'react'
import { Check, Copy, Globe, Lock } from '@/components/icons'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue
} from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { copyText } from '@/lib/copy-text'
import { cn } from '@/lib/utils'
import { ConflictReason, InlineLink } from './parts'
import { fillCopy, REMOTE_ACCESS_ANCHORS, REMOTE_ACCESS_COPY } from './remote-access-copy'

/** A web address choice: a tunnel mode, or none. */
export type WebAddressMode = 'off' | TunnelMode['mode']

export interface WebAddressDraft {
  mode: WebAddressMode
  tunnelId: string
  credentialsFile: string
  hostname: string
  url: string
}

/**
 * The tunnel mode a draft saves, or why it can't (the same rules the old
 * Tunnel address form applied). `off` saves `null`.
 */
export function webAddressFromDraft(
  draft: WebAddressDraft
): { ok: true; value: TunnelMode | null } | { ok: false; error: string } {
  switch (draft.mode) {
    case 'off':
      return { ok: true, value: null }
    case 'quick':
      return { ok: true, value: { mode: 'quick' } }
    case 'managed':
      return { ok: true, value: { mode: 'managed' } }
    case 'external': {
      try {
        const parsed = new URL(draft.url)
        if (
          parsed.protocol !== 'https:' ||
          !parsed.hostname ||
          parsed.username ||
          parsed.password ||
          draft.url.includes('?') ||
          draft.url.includes('#')
        ) {
          return {
            ok: false,
            error: 'public URL requires HTTPS without userinfo, query or fragment'
          }
        }
      } catch {
        return { ok: false, error: 'invalid public URL' }
      }
      return { ok: true, value: { mode: 'external', url: draft.url } }
    }
    case 'named': {
      const { tunnelId, credentialsFile, hostname } = draft
      if (
        !tunnelId.trim() ||
        !credentialsFile.trim() ||
        !hostname ||
        !/^[a-zA-Z0-9.-]+$/.test(hostname)
      ) {
        return { ok: false, error: 'invalid named tunnel configuration' }
      }
      return { ok: true, value: { mode: 'named', tunnelId, credentialsFile, hostname } }
    }
  }
}

function draftFrom(mode: WebAddressMode, saved: TunnelMode | null): WebAddressDraft {
  return {
    mode,
    tunnelId: saved?.mode === 'named' ? saved.tunnelId : '',
    credentialsFile: saved?.mode === 'named' ? saved.credentialsFile : '',
    hostname: saved?.mode === 'named' ? saved.hostname : '',
    url: saved?.mode === 'external' ? saved.url : ''
  }
}

/**
 * Whether `draft` differs from `base` in what it would save: the mode, plus
 * only the fields that mode uses. A leftover URL typed under another mode
 * doesn't make the row dirty.
 */
export function webAddressDirty(draft: WebAddressDraft, base: WebAddressDraft): boolean {
  if (draft.mode !== base.mode) return true
  switch (draft.mode) {
    case 'external':
      return draft.url !== base.url
    case 'named':
      return (
        draft.tunnelId !== base.tunnelId ||
        draft.credentialsFile !== base.credentialsFile ||
        draft.hostname !== base.hostname
      )
    default:
      return false
  }
}

export interface ConnectionGroupProps {
  name: string
  signedIn: boolean
  adminOff: boolean
  /**
   * The administrator policy is not unrestricted (or not known yet): the web
   * address can't change. `lockReason` says why; `null` while unresolved.
   */
  addressLocked: boolean
  lockReason: string | null
  e2eeOnly: boolean
  e2eeSaving: boolean
  onE2eeChange: (on: boolean) => void
  onSignIn: () => void
  /** The selected mode: `off` when no address runs (desktop). */
  currentMode: WebAddressMode
  savedTunnel: TunnelMode | null
  /** Whether this runtime can turn the address off (desktop only). */
  canTurnOff: boolean
  connectTunnel: ConnectTunnelChoice | null
  /** The address that opens this computer now, without any fragment. */
  currentUrl: string | null
  loading: boolean
  loadError: string | null
  onRetry: () => void
  onSaveWebAddress: (value: TunnelMode | null) => Promise<void>
  /** Desktop while remote access runs; `url` is the LAN address while Same Wi-Fi is on. */
  lan: {
    url: string | null
    on: boolean
    saving: boolean
    onChange: (on: boolean) => void
  } | null
  /**
   * Why the last Same Wi-Fi change failed, a failed restore included; shown
   * even when that left remote access off. Cleared when it is tried again.
   */
  lanError?: string | null
  onFocus: (anchorId: string) => void
}

const E2EE_SWITCH_ID = 'remote-access-e2ee-switch'
const MODE_SELECT_ID = 'remote-access-web-address-mode'
const LAN_SWITCH_ID = 'remote-access-lan-switch'

/**
 * How devices connect, in Remote access > Advanced: web address, same Wi-Fi and
 * end-to-end encrypted only. Rows only; the Advanced card holds them.
 */
export function ConnectionGroup(props: ConnectionGroupProps): React.JSX.Element {
  const [draft, setDraft] = useState<WebAddressDraft>(() =>
    draftFrom(props.currentMode, props.savedTunnel)
  )
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [copied, setCopied] = useState(false)
  const editing = useRef(false)
  useEffect(() => {
    if (!editing.current) setDraft(draftFrom(props.currentMode, props.savedTunnel))
  }, [props.currentMode, props.savedTunnel])

  const e2eeDisabled = props.adminOff || !props.signedIn || props.e2eeSaving
  const addressBlocked = props.e2eeOnly
  const addressDisabled =
    props.adminOff || props.addressLocked || addressBlocked || props.loading || busy
  const set = (patch: Partial<WebAddressDraft>): void => {
    editing.current = true
    setError(null)
    setDraft((d) => ({ ...d, ...patch }))
  }
  const dirty = webAddressDirty(draft, draftFrom(props.currentMode, props.savedTunnel))

  const save = async (): Promise<void> => {
    const parsed = webAddressFromDraft(draft)
    if (!parsed.ok) {
      setError(parsed.error)
      return
    }
    setBusy(true)
    try {
      await props.onSaveWebAddress(parsed.value)
      editing.current = false
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  return (
    <>
      <div
        id={REMOTE_ACCESS_ANCHORS.webAddress}
        data-settings-row=""
        className="flex scroll-mt-4 flex-col gap-3 px-4 py-3"
      >
        <div className="flex flex-col gap-3 @[35rem]:flex-row @[35rem]:items-start @[35rem]:gap-6">
          <div className="min-w-0 flex-1">
            <Label
              htmlFor={MODE_SELECT_ID}
              className={cn(
                'flex items-center gap-1.5 text-xs font-medium leading-4',
                addressBlocked ? 'text-muted-foreground' : 'text-foreground'
              )}
            >
              <Globe size={12} aria-hidden="true" />
              {REMOTE_ACCESS_COPY['connection.webAddress']}
            </Label>
            <p
              id={settingsDescriptionId(MODE_SELECT_ID)}
              className="mt-0.5 text-xs leading-4 text-muted-foreground"
            >
              {fillCopy('connection.webAddress.description', { name: props.name })}
            </p>
            {props.addressLocked && props.lockReason && !addressBlocked && (
              <ConflictReason reason={props.lockReason} />
            )}
            {addressBlocked && (
              <ConflictReason
                reason={REMOTE_ACCESS_COPY['conflict.e2eeWebAddress']}
                onChange={() => props.onFocus(REMOTE_ACCESS_ANCHORS.e2eeOnly)}
              />
            )}
          </div>
          <div className="w-full @[35rem]:w-64">
            <Select
              value={addressBlocked ? 'off' : draft.mode}
              disabled={addressDisabled}
              onValueChange={(value) => set({ mode: value as WebAddressMode })}
            >
              <SelectTrigger
                id={MODE_SELECT_ID}
                aria-describedby={settingsDescriptionId(MODE_SELECT_ID)}
                className="h-7 text-xs"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(props.canTurnOff || addressBlocked) && (
                  <SelectItem value="off">
                    {REMOTE_ACCESS_COPY['connection.webAddress.off']}
                  </SelectItem>
                )}
                {(props.connectTunnel?.available || draft.mode === 'managed') && (
                  <SelectItem value="managed">
                    {REMOTE_ACCESS_COPY['connection.webAddress.connect']}
                  </SelectItem>
                )}
                <SelectItem value="quick">
                  {REMOTE_ACCESS_COPY['connection.webAddress.quick']}
                </SelectItem>
                <SelectItem value="named">
                  {REMOTE_ACCESS_COPY['connection.webAddress.named']}
                </SelectItem>
                <SelectItem value="external">
                  {REMOTE_ACCESS_COPY['connection.webAddress.custom']}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>

        {!addressBlocked && (
          <>
            {props.loading && <Spinner size={12} label="Loading the web address" />}
            {props.loadError && (
              <div className="flex items-center gap-2">
                <p role="alert" className="text-xs text-destructive">
                  {props.loadError}
                </p>
                <Button type="button" variant="secondary" size="xs" onClick={props.onRetry}>
                  Try again
                </Button>
              </div>
            )}
            {props.currentUrl && draft.mode !== 'off' && !dirty && (
              <div className="flex items-center gap-2 rounded-md bg-background px-3 py-1.5 shadow-[inset_0_0_0_0.5px_oklch(var(--border))]">
                <span
                  data-testid="web-address-url"
                  className="min-w-0 flex-1 truncate font-mono text-xs text-foreground"
                >
                  {props.currentUrl}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  onClick={() => void copyText(props.currentUrl ?? '').then((ok) => setCopied(ok))}
                >
                  {copied ? <Check size={12} /> : <Copy size={12} />}
                  {REMOTE_ACCESS_COPY['connection.webAddress.copy']}
                </Button>
              </div>
            )}
            {draft.mode === 'named' && (
              <div className="grid gap-2">
                <Label htmlFor="tunnel-id" className="text-xs">
                  Tunnel ID
                </Label>
                <Input
                  id="tunnel-id"
                  className="h-7 text-xs"
                  value={draft.tunnelId}
                  disabled={addressDisabled}
                  onChange={(e) => set({ tunnelId: e.target.value })}
                />
                <Label htmlFor="tunnel-credentials" className="text-xs">
                  Credentials file path
                </Label>
                <Input
                  id="tunnel-credentials"
                  className="h-7 font-mono text-xs"
                  value={draft.credentialsFile}
                  disabled={addressDisabled}
                  onChange={(e) => set({ credentialsFile: e.target.value })}
                />
                <Label htmlFor="tunnel-hostname" className="text-xs">
                  Hostname
                </Label>
                <Input
                  id="tunnel-hostname"
                  className="h-7 font-mono text-xs"
                  value={draft.hostname}
                  disabled={addressDisabled}
                  onChange={(e) => set({ hostname: e.target.value })}
                />
                <p className="text-xs text-muted-foreground">
                  Provision DNS and Cloudflare credentials on the host. Enter only the file path.
                </p>
              </div>
            )}
            {draft.mode === 'external' && (
              <div className="grid gap-2">
                <Label htmlFor="tunnel-url" className="text-xs">
                  HTTPS URL
                </Label>
                <Input
                  id="tunnel-url"
                  className="h-7 font-mono text-xs"
                  value={draft.url}
                  disabled={addressDisabled}
                  onChange={(e) => set({ url: e.target.value })}
                />
                <p className="text-xs text-muted-foreground">
                  Route this address to the host before saving.
                </p>
              </div>
            )}
            {dirty && (
              <div className="flex flex-wrap items-center gap-3">
                <Button
                  type="button"
                  variant="secondary"
                  size="xs"
                  disabled={addressDisabled}
                  onClick={() => void save()}
                >
                  {busy ? 'Saving…' : REMOTE_ACCESS_COPY['connection.webAddress.save']}
                </Button>
                <span className="text-xs text-muted-foreground">
                  {REMOTE_ACCESS_COPY['connection.webAddress.restartCaption']}
                </span>
              </div>
            )}
            {error && (
              <p role="alert" className="text-xs text-destructive">
                {error}
              </p>
            )}
          </>
        )}
      </div>

      {props.lan && (
        <div
          id={REMOTE_ACCESS_ANCHORS.lan}
          data-settings-row=""
          className="flex scroll-mt-4 items-center gap-6 px-4 py-3"
        >
          <div className="min-w-0 flex-1">
            <label
              htmlFor={LAN_SWITCH_ID}
              className="text-xs font-medium leading-4 text-foreground"
            >
              {REMOTE_ACCESS_COPY['connection.lan']}
            </label>
            <p
              id={settingsDescriptionId(LAN_SWITCH_ID)}
              className="mt-0.5 text-xs leading-4 text-muted-foreground"
            >
              {props.lan.url
                ? fillCopy('connection.lan.description', { lanUrl: props.lan.url })
                : REMOTE_ACCESS_COPY['connection.lan.descriptionOff']}
            </p>
          </div>
          <Switch
            id={LAN_SWITCH_ID}
            aria-describedby={settingsDescriptionId(LAN_SWITCH_ID)}
            checked={props.lan.on}
            disabled={props.adminOff || props.lan.saving}
            onCheckedChange={props.lan.onChange}
          />
        </div>
      )}
      {props.lanError && (
        <div className="px-4 pb-3">
          <SettingsNotice tone="danger" role="alert">
            {props.lanError}
          </SettingsNotice>
        </div>
      )}
      <div
        id={REMOTE_ACCESS_ANCHORS.e2eeOnly}
        data-settings-row=""
        className="flex scroll-mt-4 items-center gap-6 px-4 py-3"
      >
        <div className="min-w-0 flex-1">
          <label
            htmlFor={E2EE_SWITCH_ID}
            className={cn(
              'flex items-center gap-1.5 text-xs font-medium leading-4',
              e2eeDisabled ? 'text-muted-foreground' : 'text-foreground'
            )}
          >
            <Lock size={12} aria-hidden="true" />
            {REMOTE_ACCESS_COPY['connection.e2ee']}
          </label>
          <p
            id={settingsDescriptionId(E2EE_SWITCH_ID)}
            className="mt-0.5 text-xs leading-4 text-muted-foreground"
          >
            {props.signedIn ? (
              REMOTE_ACCESS_COPY['connection.e2ee.description']
            ) : (
              <>
                {REMOTE_ACCESS_COPY['conflict.signedOut']}{' '}
                <InlineLink onClick={props.onSignIn}>
                  {REMOTE_ACCESS_COPY['thisComputer.reachable.signIn']}
                </InlineLink>
              </>
            )}
          </p>
        </div>
        <Switch
          id={E2EE_SWITCH_ID}
          aria-describedby={settingsDescriptionId(E2EE_SWITCH_ID)}
          checked={props.e2eeOnly}
          disabled={e2eeDisabled}
          onCheckedChange={props.onE2eeChange}
        />
      </div>
    </>
  )
}
