import { useEffect, useState } from 'react'
import { Zap } from '@/components/icons'
import { rowId } from '@/components/settings/row-id'
import { SettingsEmptyState } from '@/components/settings/SettingsEmptyState'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsSection } from '@/components/settings/SettingsLayout'
import { SettingsRow } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { isTauriContext } from '@/lib/tauri-runtime'
import { UseRuneRow, useRuneHandoffStatus } from './use-rune-row'

/** The address that moves this device to the Rune web client. */
export const TRY_RUNE_URL = '/?ui=rune'

/**
 * Whether this server serves the Rune web client, from `/health`'s
 * `runeClient`. `false` on desktop, before the answer, and when the probe
 * fails. The choice itself is a per-device cookie the server sets on
 * `/?ui=rune`, so nothing here touches synced settings.
 */
export function useServerHasRuneClient(): boolean {
  const [runeClient, setRuneClient] = useState(false)
  useEffect(() => {
    if (isTauriContext()) return
    let alive = true
    void fetch(`${window.location.origin}/health`, { method: 'GET' })
      .then((res) => (res.ok ? res.json() : null))
      .then((body: { runeClient?: unknown } | null) => {
        if (alive) setRuneClient(body?.runeClient === true)
      })
      .catch(() => {
        // No probe answer: keep the row hidden.
      })
    return () => {
      alive = false
    }
  }, [])
  return runeClient
}

function navigateTo(url: string): void {
  window.location.assign(url)
}

interface ExperimentalSectionProps {
  /** Test seam: replaces the page navigation. */
  navigate?: (url: string) => void
}

/** Settings → Experimental: early clients and features to try on this device. */
export function ExperimentalSection({
  navigate = navigateTo
}: ExperimentalSectionProps): React.JSX.Element {
  const runeClient = useServerHasRuneClient()
  const handoff = useRuneHandoffStatus()
  const rows: React.ReactNode[] = []
  if (handoff?.available) rows.push(<UseRuneRow key="use-rune" status={handoff} />)
  if (runeClient) rows.push(<TryRuneRow key="try-rune" navigate={navigate} />)
  return (
    <SettingsSection id="experimental">
      {rows.length > 0 ? (
        <SettingsGroup
          title="Clients"
          description="Applies to this device only. Other devices keep their own choice."
        >
          <SettingsCard>{rows}</SettingsCard>
        </SettingsGroup>
      ) : (
        <SettingsEmptyState
          icon={<Zap size={20} />}
          title="Nothing to try yet"
          description="Experiments show up here when this Troupe build offers them."
        />
      )}
    </SettingsSection>
  )
}

function TryRuneRow({ navigate }: { navigate: (url: string) => void }): React.JSX.Element {
  return (
    <SettingsRow
      id={rowId('try-rune')}
      label="Try the Rune client"
      description="Open the new Rune client on this device. Settings, About has the way back."
      layout="inline"
    >
      <Button asChild size="xs" variant="secondary">
        <a
          href={TRY_RUNE_URL}
          aria-label="Try the Rune client"
          onClick={(event) => {
            // A modified or middle click keeps the browser's own link behaviour.
            if (
              event.button !== 0 ||
              event.metaKey ||
              event.ctrlKey ||
              event.shiftKey ||
              event.altKey
            ) {
              return
            }
            event.preventDefault()
            navigate(TRY_RUNE_URL)
          }}
        >
          Try
        </a>
      </Button>
    </SettingsRow>
  )
}
