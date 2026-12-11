import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import { QRCodeSVG } from 'qrcode.react'
import { useState } from 'react'
import { AlertCircle, Check, Clock, Copy, RefreshCw, ShieldAlert } from '@/components/icons'
import { SettingsSegmented } from '@/components/settings/SettingsSegmented'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import {
  DEVICE_TRUST_COPY,
  formatPairingCountdown,
  useDevicePairing
} from '@/hooks/use-device-trust'
import { copyText } from '@/lib/copy-text'
import { logFrontendError } from '@/lib/log-api'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'

export interface ServerQrPanelProps {
  /** Whether to mint and refresh a live pairing code (default true). */
  enabled?: boolean
  /** Whether `/server/config` or tunnel state is currently loading. */
  loading?: boolean
  /** External error message when host/tunnel prerequisites failed to load. */
  error?: string | null
  /** Retry callback for external or pairing error states. */
  onRetry?: () => void
  /** Whether this host permits remote clients to hold full control. */
  allowWrites: boolean
  /** Initial access selection when `allowWrites` is permitted. */
  defaultAccess?: DeviceAccess
  /** Administrator policy pinned on the server (or `'unresolved'` while `/health` is pending). */
  remotePolicy?: ServerRemotePolicy
  /** Injectable `pairing.create` override for tests. */
  createPairing?: (access: DeviceAccess) => Promise<PairingCreateReply>
}

/**
 * Shared pairing QR panel — mounted inside `ServerQrPopover` (tool strip),
 * `ServerSection` (Settings → About on web), and `DevicesSection` (desktop).
 *
 * Every QR and copyable link comes from `pairing.create` (single-use, short
 * expiry, auto-regenerating on expiry). The `#pair=` fragment rides only in
 * the QR SVG and clipboard copy action, never in visible DOM text or logs.
 */
export function ServerQrPanel({
  enabled = true,
  loading = false,
  error = null,
  onRetry,
  allowWrites,
  defaultAccess,
  remotePolicy = 'unresolved',
  createPairing
}: ServerQrPanelProps): React.JSX.Element {
  const canFullControl = allowWrites && remotePolicy === 'unrestricted'
  const [userChoice, setUserChoice] = useState<DeviceAccess | null>(null)
  const [copiedUrl, setCopiedUrl] = useState(false)
  const [copyError, setCopyError] = useState(false)

  const effectiveAccess: DeviceAccess = canFullControl
    ? (userChoice ?? defaultAccess ?? 'full-control')
    : 'view-only'
  const pairing = useDevicePairing({
    enabled: enabled && !loading && !error,
    access: effectiveAccess,
    remotePolicy,
    createPairing
  })

  const accessSelector = (
    <div className="flex items-center justify-between gap-2">
      <span className="text-xs font-medium text-foreground">Access</span>
      <SettingsSegmented<DeviceAccess>
        label="Device access"
        value={effectiveAccess}
        disabled={
          remotePolicy === 'off' ||
          remotePolicy === 'unresolved' ||
          pairing.status === 'policy-off' ||
          pairing.errorKind === 'not-allowed'
        }
        options={[
          { value: 'view-only', label: DEVICE_TRUST_COPY.viewOnlyLabel },
          {
            value: 'full-control',
            label: DEVICE_TRUST_COPY.fullControlLabel,
            disabled: !canFullControl
          }
        ]}
        onValueChange={(next) => {
          setCopiedUrl(false)
          setCopyError(false)
          setUserChoice(next)
        }}
      />
    </div>
  )

  if (loading) {
    return (
      <div className="flex items-center justify-center py-6">
        <Spinner label="Loading server address" />
      </div>
    )
  }

  if (error) {
    return (
      <div className="space-y-2">
        <div className="flex items-start gap-2 text-sm text-destructive bg-destructive/10 border border-destructive/30 rounded-md px-3 py-2">
          <AlertCircle className="w-4 h-4 mt-0.5 shrink-0" />
          <span className="min-w-0 [overflow-wrap:anywhere]">{error}</span>
        </div>
        {onRetry && (
          <Button type="button" size="xs" variant="outline" onClick={onRetry}>
            Try again
          </Button>
        )}
      </div>
    )
  }

  if (remotePolicy === 'unresolved') {
    return (
      <div className="flex items-center justify-center py-6">
        <Spinner label="Checking remote access policy" />
      </div>
    )
  }

  if (remotePolicy === 'off' || pairing.status === 'policy-off') {
    return (
      <div className="space-y-2.5">
        <div className="flex items-start gap-2 text-xs text-muted-foreground bg-muted/50 border border-border rounded-md px-3 py-2.5">
          <AlertCircle className="w-4 h-4 mt-0.5 shrink-0 text-muted-foreground" />
          <span>{DEVICE_TRUST_COPY.adminOff}</span>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="xs"
          disabled
          className="w-full min-h-8 max-sm:min-h-11 [&_svg]:size-3.5"
          aria-label="Copy server link"
        >
          <Copy aria-hidden="true" />
          Copy link
        </Button>
      </div>
    )
  }

  if (pairing.status === 'error') {
    const canRetry = pairing.errorKind === 'network' || pairing.errorKind === 'unavailable'
    return (
      <div className="space-y-2.5">
        {accessSelector}
        <div
          role="alert"
          className="flex items-start gap-2 text-sm text-destructive bg-destructive/10 border border-destructive/30 rounded-md px-3 py-2"
        >
          <AlertCircle className="w-4 h-4 mt-0.5 shrink-0" />
          <span className="min-w-0 [overflow-wrap:anywhere]">{pairing.errorMessage}</span>
        </div>
        {canRetry ? (
          <Button
            type="button"
            size="xs"
            variant="outline"
            onClick={() => {
              onRetry?.()
              pairing.regenerate()
            }}
          >
            Try again
          </Button>
        ) : null}
      </div>
    )
  }

  if (pairing.status !== 'ready' || !pairing.url) {
    return (
      <div className="space-y-2.5">
        {accessSelector}
        <div className="flex items-center justify-center py-6">
          <Spinner label="Creating pairing code" />
        </div>
      </div>
    )
  }

  const pairingUrl = pairing.url

  const handleCopyLink = async (): Promise<void> => {
    const copied = await copyText(pairingUrl)
    if (!copied) {
      setCopiedUrl(false)
      setCopyError(true)
      void logFrontendError({
        level: 'warn',
        source: 'ServerQrPanel',
        message: 'copy pairing link failed'
      })
      return
    }
    setCopyError(false)
    setCopiedUrl(true)
    setTimeout(() => setCopiedUrl(false), 1500)
    void logFrontendError({
      level: 'info',
      source: 'ServerQrPanel',
      message: `copied pairing link (access=${pairing.effectiveAccess})`
    })
  }

  return (
    <div className="space-y-2.5">
      {accessSelector}
      {/* White pad so the black QR modules stay readable in dark themes.
          marginSize is the 4-module quiet zone inside the SVG. */}
      <div className="flex justify-center">
        <div className="rounded-lg bg-primary-foreground p-2">
          <QRCodeSVG value={pairingUrl} size={160} level="M" marginSize={4} />
        </div>
      </div>
      {pairing.displayOrigin ? (
        <p className="text-center font-mono text-xs text-muted-foreground break-all">
          {pairing.displayOrigin}
        </p>
      ) : null}
      <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
        <span className="inline-flex items-center gap-1.5 tabular-nums">
          <Clock className="size-3.5 shrink-0" aria-hidden="true" />
          <span>{formatPairingCountdown(pairing.remainingMs)}</span>
        </span>
        <Button
          type="button"
          variant="ghost"
          size="xs"
          disabled={pairing.regenerating}
          onClick={pairing.regenerate}
          className="h-6 px-2 text-xs"
        >
          <RefreshCw className="size-3" aria-hidden="true" />
          {pairing.regenerating ? 'Refreshing…' : 'New code'}
        </Button>
      </div>
      {remotePolicy === 'view-only' ? (
        <p className="text-center text-xs text-muted-foreground">
          {DEVICE_TRUST_COPY.adminViewOnly}
        </p>
      ) : null}
      <div className="flex items-start gap-2 text-xs text-warning bg-warning/10 border border-warning/30 rounded-md px-3 py-2">
        <ShieldAlert className="w-4 h-4 mt-0.5 shrink-0" />
        <span>
          {pairing.effectiveAccess === 'full-control'
            ? DEVICE_TRUST_COPY.fullControlWarning
            : DEVICE_TRUST_COPY.viewOnlyWarning}
        </span>
      </div>
      <Button
        type="button"
        variant="secondary"
        size="xs"
        onClick={() => void handleCopyLink()}
        className="w-full min-h-8 max-sm:min-h-11 [&_svg]:size-3.5"
        aria-label="Copy server link"
      >
        {copiedUrl ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />}
        {copiedUrl ? 'Copied' : 'Copy link'}
      </Button>
      {copyError && (
        <p role="alert" className="text-xs text-destructive">
          Could not copy the link.
        </p>
      )}
    </div>
  )
}
