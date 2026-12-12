import { useEffect, useState } from 'react'
import { AlertCircle, Monitor } from '@/components/icons'
import { ServerQrPanel } from '@/components/ServerQrPanel'
import { ToolStrip } from '@/components/shell/tool-strip/ToolStrip'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { remotePolicyAdminText } from '@/hooks/use-server-remote-policy'
import { useTunnelAddress } from '@/hooks/use-tunnel-address'
import { remoteServerApi } from '@/lib/api'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import { TunnelAddressSettings } from '@/pages/app-preferences/server-section'
import { useRemoteStatus, useRemoteStatusStore } from '@/stores/remote-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

/**
 * Tool strip popover for remote agent access (desktop shared-live host only).
 *
 * Enabling starts the in-process localhost web server + a built-in cloudflared
 * tunnel. Once running, the popover mints a short-lived, single-use `#pair=`
 * QR/link through `pairing.create` (`ServerQrPanel`) so every newly paired
 * device enters per-device approval and revocation instead of sharing the
 * legacy `#token=` bearer secret.
 */
export function RemoteAccessPopover(): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const tunnel = useTunnelAddress()
  const remoteStatus = useRemoteStatus()
  const [remoteBusy, setRemoteBusy] = useState(false)
  const [remoteError, setRemoteError] = useState<string | null>(null)
  // The access level the next start asks for, shared with Settings > Troupe
  // Connect. While sharing runs, the switch shows the running host's level
  // instead (fixed until it is restarted).
  const allowWritesChoice = useRemoteStatusStore((s) => s.allowWritesChoice)
  const setAllowWritesChoice = useRemoteStatusStore((s) => s.setAllowWritesChoice)

  const isRunning = remoteStatus?.running ?? false
  // Fail closed until `remote_server_status` resolves the authoritative policy.
  const remotePolicy: ServerRemotePolicy = remoteStatus?.remotePolicy ?? 'unresolved'
  const remotePolicyText = remotePolicyAdminText(remotePolicy)
  const remoteWritesLocked = remotePolicy !== 'unrestricted'
  const allowWrites = remoteWritesLocked
    ? false
    : isRunning
      ? (remoteStatus?.allowWrites ?? false)
      : allowWritesChoice
  // Non-blocking tunnel status hint: `pairing.create` chooses LAN or tunnel
  // authoritatively (or returns PAIRING_UNAVAILABLE) regardless of tunnelUrl.
  const tunnelUrl = remoteStatus?.tunnelUrl ?? null
  // Track whether a tunnel URL was ever seen this session so the popover can
  // distinguish "Starting tunnel…" (never connected) from "Tunnel
  // disconnected" (was connected, now gone — the 3s status poll cleared it).
  const [sawUrl, setSawUrl] = useState(false)
  useEffect(() => {
    if (tunnelUrl) setSawUrl(true)
    if (!isRunning) setSawUrl(false)
  }, [tunnelUrl, isRunning])

  const handleRemoteToggle = async (enable: boolean): Promise<void> => {
    setRemoteBusy(true)
    setRemoteError(null)
    try {
      const result = enable
        ? await (allowWritesChoice && !remoteWritesLocked
            ? remoteServerApi.start({ allowWrites: true })
            : remoteServerApi.start())
        : await remoteServerApi.stop()
      if (result.success) {
        useRemoteStatusStore.getState().setStatus(result.data)
        // Browsers read the project list, the MCP servers and chat history
        // from the host directly, so nothing is seeded here.
      } else {
        setRemoteError(result.error)
      }
    } catch (error) {
      setRemoteError(error instanceof Error ? error.message : String(error))
    } finally {
      setRemoteBusy(false)
    }
  }

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <ToolStrip.Button
          label="Remote access"
          aria-label="Remote terminal access"
          aria-pressed={isRunning}
          className="data-[state=open]:bg-foreground/[0.06] data-[state=open]:text-foreground"
          icon={<Monitor size={14} aria-hidden className={cn(isRunning && 'text-connection')} />}
          badge={isRunning ? <span className="sr-only">Remote access enabled</span> : undefined}
        />
      </PopoverTrigger>
      <PopoverContent side="left" align="end" className="w-72 p-4">
        <div className="space-y-3">
          <div>
            <h4 className="font-medium text-sm text-foreground">Remote Agent Access</h4>
            <p className="text-xs text-muted-foreground mt-1">
              Scan the QR to open your live agent sessions on a phone, on any network.
            </p>
          </div>

          <div className="flex items-center justify-between gap-3">
            <div className="flex-1 min-w-0">
              <div className="text-sm text-foreground">Enable remote access</div>
              <div className="text-xs text-muted-foreground mt-0.5">
                Starts a local server + a cloudflared tunnel.
              </div>
            </div>
            <Switch
              checked={isRunning}
              disabled={remoteBusy || remotePolicy !== 'unrestricted'}
              onCheckedChange={(checked) => void handleRemoteToggle(checked)}
              aria-label="Toggle remote terminal access"
            />
          </div>

          <div className="flex items-center justify-between gap-3">
            <div className="flex-1 min-w-0">
              <div className="text-sm text-foreground">Allow full control</div>
              <div className="text-xs text-muted-foreground mt-0.5">
                {isRunning
                  ? 'Turn remote access off to change this.'
                  : 'Let remote devices prompt agents, run commands, and edit files. Off: view only.'}
              </div>
            </div>
            <Switch
              checked={allowWrites}
              disabled={remoteBusy || isRunning || remoteWritesLocked}
              onCheckedChange={setAllowWritesChoice}
              aria-label="Allow remote devices full control"
            />
          </div>

          {remotePolicy === 'unresolved' ? (
            <div role="status" className="flex items-center gap-2 text-xs text-muted-foreground">
              <Spinner size={12} decorative />
              <span>Checking remote access status…</span>
            </div>
          ) : remotePolicyText ? (
            <p className="text-xs text-muted-foreground">{remotePolicyText}</p>
          ) : null}

          <TunnelAddressSettings
            disabled={remotePolicy !== 'unrestricted'}
            adminText={remotePolicyText}
            running={isRunning}
            {...tunnel}
            loading={tunnel.loading || remoteBusy}
            onSave={async (mode) => {
              setRemoteBusy(true)
              try {
                await tunnel.save(mode, allowWritesChoice)
              } finally {
                setRemoteBusy(false)
              }
            }}
            onRetry={tunnel.retry}
          />

          {remoteError && (
            <div className="flex items-start gap-2 text-sm text-destructive bg-destructive/10 border border-destructive/30 rounded-md px-3 py-2">
              <AlertCircle className="w-4 h-4 mt-0.5 shrink-0" />
              <span className="min-w-0 [overflow-wrap:anywhere]">{remoteError}</span>
            </div>
          )}

          {isRunning && (
            <div className="space-y-2">
              <ServerQrPanel
                enabled={open && isRunning}
                allowWrites={allowWrites}
                remotePolicy={remotePolicy}
              />
              <p className="text-[11px] text-muted-foreground">
                {tunnelUrl
                  ? tunnel.loading || tunnel.error
                    ? 'Check the tunnel address settings for restart behavior.'
                    : tunnel.saved.mode === 'quick'
                      ? 'This address changes every time the tunnel restarts'
                      : 'This address stays the same across restarts'
                  : sawUrl
                    ? 'Tunnel disconnected — toggle off and on to retry'
                    : 'Starting tunnel…'}
              </p>
            </div>
          )}

          <div className="border-t-[0.5px] border-border pt-2.5">
            <Button
              type="button"
              variant="secondary"
              size="xs"
              className="w-full"
              onClick={() => useSettingsModalStore.getState().openApp('troupe-connect')}
            >
              Open Troupe Connect
            </Button>
          </div>
        </div>
      </PopoverContent>
    </Popover>
  )
}
