import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'
import { useCallback, useEffect, useRef, useState } from 'react'
import { PRIVACY_COPY } from '@/components/settings/privacy/privacy-copy'
import { logFrontendError } from '@/lib/log-api'
import { useTelemetryConsentStore } from '@/stores/telemetry-consent-store'

export interface TelemetryConsentState {
  view: TelemetryView | null
  error: string | null
  viewOnly: boolean
  change(change: TelemetryConsentChange): Promise<boolean>
  reload(): Promise<void>
}

export function useTelemetryConsent(visible = true): TelemetryConsentState {
  const view = useTelemetryConsentStore((s) => s.view)
  const [error, setError] = useState<string | null>(null)
  const [viewOnly, setViewOnly] = useState(false)
  const mounted = useRef(true)
  const latestChange = useRef(0)

  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])

  const reload = useCallback(async () => {
    const result = await useTelemetryConsentStore.getState().load()
    if (!mounted.current) return
    if (result.success) {
      setError(null)
      return
    }
    void logFrontendError({
      level: 'warn',
      source: 'telemetry-api',
      message: `read consent failed: code=${result.code}`
    })
    setError(PRIVACY_COPY['error.load'])
  }, [])

  useEffect(() => {
    if (visible) void reload()
  }, [visible, reload])

  const change = useCallback(async (next: TelemetryConsentChange) => {
    const request = ++latestChange.current
    const result = await useTelemetryConsentStore.getState().change(next)
    if (!mounted.current || request !== latestChange.current) return result.success
    if (result.success) {
      setError(null)
      return true
    }
    if (result.code === 'FORBIDDEN') setViewOnly(true)
    else setError(PRIVACY_COPY['error.save'])
    return false
  }, [])

  return { view, error, viewOnly, change, reload }
}
