/**
 * Web-only "Server" preferences page (gh-1105): reconfigure the
 * `termul-server` the browser is connected to — address, port, updates —
 * using the same {@link ServerSetupWizard} as first-run setup, in
 * `mode="reconfigure"` pre-filled from `GET /server/config`.
 *
 * Applying persists `server-config.json` and restarts the server, so the
 * page warns up front and the wizard hands off to the restarting screen
 * (the browser is polled+redirected to the new origin, with `#token=` when
 * the server issued a web auth token).
 *
 * The page is hidden on the desktop app (no `termul-server` to configure —
 * the mirror of `UpdatesSection`'s desktop-only gate, issue #843). On a
 * desktop shared-live host the `/server/config` routes aren't registered
 * (404) — the fetch failure surfaces as the error state with Try again.
 *
 * Who can connect, the tunnel address and pairing live in Settings > Remote
 * access (#2840); this page links there instead.
 */

import type { ServerSetupAnswers } from '@shared/types/server-setup.types'
import { useEffect, useState } from 'react'
import {
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import { rowId } from '@/components/settings/row-id'
import {
  SETTINGS_CARD_CLASS,
  SettingsCard,
  SettingsGroup
} from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow } from '@/components/settings/SettingsRow'
import { ServerSetupWizard } from '@/components/setup/ServerSetupWizard'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { hostLocalCredential } from '@/lib/host-local-credential'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext, retryServerRemotePolicy } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import { webSetupApi } from '@/lib/web-setup-api'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

/** The web-only Server section of About. Renders nothing on the desktop. */
export function ServerSection(): React.JSX.Element | null {
  // Web-only (AGENTS.md): the whole page is hidden on the desktop runtime.
  if (isTauriContext()) return null
  return <ServerSectionInner />
}

function ServerSectionInner(): React.JSX.Element {
  const [config, setConfig] = useState<ServerSetupAnswers | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [attempt, setAttempt] = useState(0)
  // Remote access changes "Let my devices make changes" live, but only with
  // the host-local credential. A browser without it (a localhost owner that
  // opened the page directly) keeps the restart-based switch here.
  const [canChangeWritesLive] = useState(() => hostLocalCredential() !== undefined)

  // biome-ignore lint/correctness/useExhaustiveDependencies: attempt intentionally re-runs the load (Try again button)
  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    void webSetupApi
      .getServerConfig()
      .then((res) => {
        if (cancelled) return
        if (res.success) {
          setConfig(res.data.config)
          setLoading(false)
        } else {
          void logFrontendError({
            level: 'warn',
            source: 'ServerSection',
            message: `GET /server/config failed (code ${res.code})`
          })
          setError('Could not load the server settings.')
          setLoading(false)
        }
      })
      .catch((err) => {
        if (cancelled) return
        void logFrontendError({
          level: 'warn',
          source: 'ServerSection',
          message: `GET /server/config threw: ${err instanceof Error ? err.message : String(err)}`
        })
        setError('Could not load the server settings.')
        setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [attempt])

  return (
    <>
      <SettingsGroup title="Server">
        <SettingsNotice tone="warning">
          Saving these settings restarts the server. You're taken to the new address automatically —
          anyone else connected has to reload.
        </SettingsNotice>
        <div id={rowId('server-config')} className="scroll-mt-4">
          {loading ? (
            <div className={cn('flex items-center justify-center py-6', SETTINGS_CARD_CLASS)}>
              <Spinner label="Loading server settings" />
            </div>
          ) : error ? (
            <div className={cn('flex items-center gap-3 px-4 py-3', SETTINGS_CARD_CLASS)}>
              <p role="alert" className="min-w-0 flex-1 text-xs text-destructive">
                {error}
              </p>
              <Button
                type="button"
                size="xs"
                variant="secondary"
                onClick={() => {
                  retryServerRemotePolicy()
                  setAttempt((n) => n + 1)
                }}
              >
                Try again
              </Button>
            </div>
          ) : config ? (
            <ServerSetupWizard
              mode="reconfigure"
              initial={config}
              hideRemoteWrites={canChangeWritesLive}
            />
          ) : null}
        </div>
        <SettingsCard>
          <SettingsRow
            id={rowId('who-can-connect')}
            label={REMOTE_ACCESS_COPY['about.whoCanConnect']}
            description={REMOTE_ACCESS_COPY['about.whoCanConnect.description']}
            layout="inline"
          >
            <Button
              type="button"
              size="xs"
              variant="secondary"
              onClick={() => useSettingsModalStore.getState().setAppPage(REMOTE_ACCESS_PAGE_ID)}
            >
              {REMOTE_ACCESS_COPY['page.title']}
            </Button>
          </SettingsRow>
        </SettingsCard>
      </SettingsGroup>
    </>
  )
}
