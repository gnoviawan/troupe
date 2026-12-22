import type { TelemetryConsentChange } from '@shared/types/telemetry.types'
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { TOUCH_HIT_AREA_CLASS } from '@/components/phone-modal-classes'
import { Button } from '@/components/ui/button'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { toast } from '@/components/ui/sonner'
import { Switch } from '@/components/ui/switch'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import { useNativeWebviewOcclusion } from '@/hooks/use-native-webview-occlusion'
import { logFrontendError } from '@/lib/log-api'
import {
  getServerCapabilitySnapshot,
  isTauriContext,
  subscribeServerCapability
} from '@/lib/tauri-runtime'
import {
  answered,
  answersChange,
  DEFAULT_PRIVACY_ANSWERS,
  needsNotice,
  type PrivacyAnswers,
  recordedAnswers,
  unsavedOnboardingAnswers
} from '@/lib/telemetry-api'
import { cn } from '@/lib/utils'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import { PRIVACY_COPY as C, PRIVACY_PAGE_ID } from './privacy-copy'

function useWritesAdmitted(): boolean {
  const capability = useSyncExternalStore(subscribeServerCapability, getServerCapabilitySnapshot())
  return isTauriContext() || (capability.resolved && capability.admitted)
}

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'privacy-notice', message })
}

export const PRIVACY_NOTICE_TOAST_ID = 'privacy-notice'

export const NOTICE_SEEN_AFTER_MS = 4000
const SEEN_TICK_MS = 500

function isFrontToastOnScreen(element: HTMLElement | null): boolean {
  if (!element || document.visibilityState !== 'visible') return false
  if (element.getClientRects().length === 0) return false
  return element.closest('[data-sonner-toast]')?.getAttribute('data-front') === 'true'
}

export function PrivacyNoticeCard(): null {
  const writes = useWritesAdmitted()
  const [open, setOpen] = useState(false)

  useEffect(() => {
    if (!writes) return
    let live = true
    void useTelemetryConsentStore
      .getState()
      .load()
      .then((result) => {
        if (live && result.success && needsNotice(result.data)) setOpen(true)
      })
    return () => {
      live = false
    }
  }, [writes])

  useEffect(() => {
    if (!open) return
    toast.custom(() => <PrivacyNotice />, {
      id: PRIVACY_NOTICE_TOAST_ID,
      duration: Number.POSITIVE_INFINITY
    })
    return () => {
      toast.dismiss(PRIVACY_NOTICE_TOAST_ID)
    }
  }, [open])

  return null
}

function PrivacyNotice(): React.JSX.Element {
  const view = useTelemetryConsentStore((s) => s.view)
  const noticedNow = view !== null && view.noticed_at_ms !== null
  const [seed] = useState(() => unsavedOnboardingAnswers.read())
  const seedPendingNow = seed !== null && !noticedNow
  const [saving, setSaving] = useState<PrivacyAnswers | null>(null)
  const answers =
    saving ?? (seedPendingNow ? seed : view ? recordedAnswers(view) : DEFAULT_PRIVACY_ANSWERS)
  const [error, setError] = useState<string | null>(null)
  const latest = useRef(answers)
  latest.current = answers
  const seedPending = useRef(seedPendingNow)
  seedPending.current = seedPendingNow
  const noticed = useRef(noticedNow)
  noticed.current = noticedNow
  const latestRequest = useRef(0)
  const ref = useRef<HTMLElement>(null)
  const isMobileShell = useMobileWebShell()
  useNativeWebviewOcclusion(true, 'docked')

  const record = useCallback((next: PrivacyAnswers, usageChanged = false) => {
    const change: TelemetryConsentChange = seedPending.current
      ? answersChange(next)
      : usageChanged
        ? { noticed: true, usage: answered(next.usage) }
        : { noticed: true }
    const request = ++latestRequest.current
    setError(null)
    void useTelemetryConsentStore
      .getState()
      .change(change)
      .then((result) => {
        if (request === latestRequest.current) setSaving(null)
        if (result.success) {
          unsavedOnboardingAnswers.clear()
          log('info', `notice recorded${usageChanged ? ' with usage' : ''}`)
          return
        }
        log('warn', `notice not recorded (${result.code})`)
        setError(C['error.save'])
      })
  }, [])

  useEffect(() => {
    let seenMs = 0
    const timer = window.setInterval(() => {
      seenMs = isFrontToastOnScreen(ref.current) ? seenMs + SEEN_TICK_MS : 0
      if (!noticed.current && seenMs < NOTICE_SEEN_AFTER_MS) return
      window.clearInterval(timer)
      if (!noticed.current) record(latest.current)
    }, SEEN_TICK_MS)
    return () => window.clearInterval(timer)
  }, [record])

  const close = (reason: string): void => {
    if (!noticedNow) record(answers)
    log('info', `${reason}: usage=${answers.usage ? 'on' : 'off'}`)
    toast.dismiss(PRIVACY_NOTICE_TOAST_ID)
  }

  return (
    <section
      ref={ref}
      aria-labelledby="privacy-notice-title"
      data-testid="privacy-notice"
      className="flex max-h-[calc(100dvh-2rem)] w-full flex-col gap-3 overflow-y-auto overscroll-contain rounded-lg border border-border bg-card p-4 text-foreground shadow-lg"
    >
      <div className="flex flex-col gap-1">
        <h2 id="privacy-notice-title" className="text-sm font-medium text-foreground">
          {C['notice.title']}
        </h2>
        <p className="text-xs text-muted-foreground">{C['notice.body']}</p>
      </div>
      <div className="flex items-center justify-between gap-3">
        <label htmlFor="privacy-notice-usage" className="text-xs font-medium text-foreground">
          {C['answers.usage.label']}
        </label>
        <Switch
          id="privacy-notice-usage"
          size={isMobileShell ? 'ios' : 'sm'}
          checked={answers.usage}
          onCheckedChange={(usage) => {
            const next = { ...answers, usage }
            setSaving(next)
            record(next, true)
          }}
        />
      </div>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <div className="flex items-center justify-between gap-3">
        <button
          type="button"
          className={cn(
            'rounded-sm text-xs text-muted-foreground underline-offset-2 transition-colors hover:text-foreground hover:underline',
            FOCUS_RING_CLASS,
            TOUCH_HIT_AREA_CLASS
          )}
          onClick={() => {
            close('Privacy settings')
            useSettingsModalStore.getState().openApp(PRIVACY_PAGE_ID)
          }}
        >
          {C['notice.settings']}
        </button>
        <Button
          variant="secondary"
          size="sm"
          className="pointer-coarse:min-h-11"
          onClick={() => close('Got it')}
        >
          {C['notice.gotIt']}
        </Button>
      </div>
    </section>
  )
}
