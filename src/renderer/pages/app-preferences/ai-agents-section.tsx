import { useCallback, useEffect, useState } from 'react'
import { AcpAgentsSettings } from '@/components/settings/AcpAgentsSettings'
import { rowId } from '@/components/settings/row-id'
import { SettingsDisclosure } from '@/components/settings/SettingsDisclosure'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsSection } from '@/components/settings/SettingsLayout'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSelect } from '@/components/settings/SettingsSelect'
import { SettingsSwitchRow } from '@/components/settings/SettingsSwitchRow'
import { useUpdateAppSetting } from '@/hooks/use-app-settings'
import type { AcpTimeLimitsStatus, AgentIdleWindowStatus } from '@/lib/acp-api'
import { acpApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useSuggestAutomations } from '@/stores/app-settings-store'
import {
  ACP_SESSION_NEW_TIMEOUT_OPTIONS,
  ACP_SESSION_REOPEN_TIMEOUT_OPTIONS,
  ACP_TURN_IDLE_TIMEOUT_OPTIONS,
  ACP_TURN_TIMEOUT_OPTIONS,
  AGENT_IDLE_WINDOW_OPTIONS,
  formatAgentIdleWindow
} from '@/types/settings'

interface AiAgentsSectionProps {
  acpTurnTimeoutSecs: number | null
  acpTurnIdleTimeoutSecs: number | null
  acpSessionNewTimeoutSecs: number | null
  acpSessionReopenTimeoutSecs: number | null
  agentIdleWindowSecs: number | null
  handleAcpTurnTimeoutChange: (value: number | null) => void | Promise<void>
  handleAcpTurnIdleTimeoutChange: (value: number | null) => void | Promise<void>
  handleAcpSessionNewTimeoutChange: (value: number | null) => void | Promise<void>
  handleAcpSessionReopenTimeoutChange: (value: number | null) => void | Promise<void>
  handleAgentIdleWindowChange: (value: number | null) => void
}

interface TimeoutChoice {
  value: number | null
  label: string
}

function formatLimit(secs: number | null, fallback: string): string {
  if (secs === null) return fallback
  return formatAgentIdleWindow(secs)
}

const TIME_LIMIT_LABELS: ReadonlyArray<[keyof AcpTimeLimitsStatus, string]> = [
  ['turnIdle', 'If an answer goes quiet'],
  ['turn', 'Longest one answer'],
  ['sessionNew', 'Start a new chat'],
  ['sessionReopen', 'Open a saved chat']
]

const toOptions = (options: TimeoutChoice[]) =>
  options.map((option) => ({
    value: option.value === null ? 'none' : String(option.value),
    label: option.label
  }))

function TimeoutRow({
  id,
  label,
  value,
  options,
  help,
  onChange
}: {
  id: string
  label: string
  value: number | null
  options: TimeoutChoice[]
  help: string
  onChange: (value: number | null) => void
}): React.JSX.Element {
  return (
    <SettingsRow id={rowId(id)} htmlFor={id} label={label} description={help}>
      <SettingsSelect
        id={id}
        aria-describedby={settingsDescriptionId(id)}
        options={toOptions(options)}
        value={value === null ? 'none' : String(value)}
        onValueChange={(next) => onChange(next === 'none' ? null : Number.parseInt(next, 10))}
      />
    </SettingsRow>
  )
}

export function AiAgentsSection({
  acpTurnTimeoutSecs,
  acpTurnIdleTimeoutSecs,
  acpSessionNewTimeoutSecs,
  acpSessionReopenTimeoutSecs,
  agentIdleWindowSecs,
  handleAcpTurnTimeoutChange,
  handleAcpTurnIdleTimeoutChange,
  handleAcpSessionNewTimeoutChange,
  handleAcpSessionReopenTimeoutChange,
  handleAgentIdleWindowChange
}: AiAgentsSectionProps): React.JSX.Element {
  const isDesktop = isTauriContext()
  const [liveWindow, setLiveWindow] = useState<AgentIdleWindowStatus | null>(null)
  const [liveWindowFailed, setLiveWindowFailed] = useState(false)

  useEffect(() => {
    // `agentIdleWindowSecs` is the refetch key. The host answer can differ
    // from the saved value when TERMUL_AGENT_IDLE_REAP_SECS is set.
    let cancelled = false
    void agentIdleWindowSecs
    void acpApi
      .getAgentIdleWindow()
      .then((status) => {
        if (cancelled) return
        setLiveWindow(status)
        setLiveWindowFailed(false)
      })
      .catch((error: unknown) => {
        if (cancelled) return
        setLiveWindow(null)
        setLiveWindowFailed(true)
        void logFrontendError({
          level: 'warn',
          source: 'AiAgentsSection.idleWindow',
          message: `Failed to read the agent idle window: ${error instanceof Error ? error.message : String(error)}`
        })
      })
    return () => {
      cancelled = true
    }
  }, [agentIdleWindowSecs])

  // The host's time limits, read from a server. The desktop has no server to
  // ask: its choices apply directly.
  const [liveLimits, setLiveLimits] = useState<AcpTimeLimitsStatus | null>(null)
  const refreshLiveLimits = useCallback(async (): Promise<void> => {
    if (isDesktop) return
    try {
      setLiveLimits(await acpApi.getTimeLimits())
    } catch (error) {
      setLiveLimits(null)
      void logFrontendError({
        level: 'warn',
        source: 'AiAgentsSection.timeLimits',
        message: `Failed to read the ACP time limits: ${error instanceof Error ? error.message : String(error)}`
      })
    }
  }, [isDesktop])
  useEffect(() => {
    void refreshLiveLimits()
  }, [refreshLiveLimits])
  // Pick a limit, then read back what the host uses: a server setting can win.
  const applyLimit =
    (handler: (value: number | null) => void | Promise<void>) =>
    async (value: number | null): Promise<void> => {
      await handler(value)
      await refreshLiveLimits()
    }
  const envLockedLimits = liveLimits
    ? TIME_LIMIT_LABELS.filter(([key]) => liveLimits[key].source === 'env')
    : []

  const envLocksWindow = liveWindow?.source === 'env'
  const operatorLocksWindow = liveWindow?.source === 'operator'

  const timeLimitsSummary = `Quiet answer ${formatLimit(acpTurnIdleTimeoutSecs, 'no limit')} · longest answer ${formatLimit(acpTurnTimeoutSecs, 'no limit')} · new chat ${formatLimit(acpSessionNewTimeoutSecs, '1 minute')} · saved chat ${formatLimit(acpSessionReopenTimeoutSecs, '1 minute')}`

  return (
    <SettingsSection id="ai-agents">
      <AcpAgentsSettings />
      <SettingsGroup title="Chats" description="Idle cleanup and automation suggestions.">
        <SettingsCard>
          <TimeoutRow
            id="agent-idle-window"
            label="Close idle chats after"
            value={agentIdleWindowSecs === 1800 ? null : agentIdleWindowSecs}
            options={AGENT_IDLE_WINDOW_OPTIONS}
            onChange={handleAgentIdleWindowChange}
            help="A chat closes after you leave it this long. A running answer or a waiting question keeps it open."
          />
          <SuggestAutomationsRow />
        </SettingsCard>
        {(envLocksWindow || operatorLocksWindow) && liveWindow ? (
          <SettingsNotice>
            Using {formatAgentIdleWindow(liveWindow.secs)} from server setup. This menu applies
            after a restart without that setup.
          </SettingsNotice>
        ) : null}
        {liveWindowFailed ? (
          <SettingsNotice>
            Could not read the current time. Your choice is still saved.
          </SettingsNotice>
        ) : null}
      </SettingsGroup>
      <SettingsDisclosure
        title="Advanced: time limits"
        description="Response and startup timeouts for agent chats."
        summary={timeLimitsSummary}
      >
        <TimeoutRow
          id="acp-turn-idle-timeout"
          label="If an answer goes quiet"
          value={acpTurnIdleTimeoutSecs}
          options={ACP_TURN_IDLE_TIMEOUT_OPTIONS}
          onChange={applyLimit(handleAcpTurnIdleTimeoutChange)}
          help="Cancel the answer after this long with no update."
        />
        <TimeoutRow
          id="acp-turn-timeout"
          label="Longest one answer"
          value={acpTurnTimeoutSecs}
          options={ACP_TURN_TIMEOUT_OPTIONS}
          onChange={applyLimit(handleAcpTurnTimeoutChange)}
          help="Stop an answer that is still writing."
        />
        <TimeoutRow
          id="acp-session-new-timeout"
          label="Start a new chat"
          value={acpSessionNewTimeoutSecs === 60 ? null : acpSessionNewTimeoutSecs}
          options={ACP_SESSION_NEW_TIMEOUT_OPTIONS}
          onChange={applyLimit(handleAcpSessionNewTimeoutChange)}
          help="How long to wait for the agent to start."
        />
        <TimeoutRow
          id="acp-session-reopen-timeout"
          label="Open a saved chat"
          value={acpSessionReopenTimeoutSecs === 60 ? null : acpSessionReopenTimeoutSecs}
          options={ACP_SESSION_REOPEN_TIMEOUT_OPTIONS}
          onChange={applyLimit(handleAcpSessionReopenTimeoutChange)}
          help="How long to wait. A long chat can need more time."
        />
        {liveLimits
          ? envLockedLimits.map(([key, label]) => (
              <SettingsNotice key={key}>
                {label}: using {formatAgentIdleWindow(liveLimits[key].secs ?? 0)} from server setup.
                This menu applies after a restart without that setup.
              </SettingsNotice>
            ))
          : null}
      </SettingsDisclosure>
    </SettingsSection>
  )
}

function SuggestAutomationsRow(): React.JSX.Element {
  const enabled = useSuggestAutomations()
  const updateSetting = useUpdateAppSetting()
  return (
    <SettingsSwitchRow
      id="suggest-automations"
      label="Suggest automations from repeated chats"
      description="Offer to schedule something you ask on several days."
      checked={enabled}
      onToggle={(on) => void updateSetting('suggestAutomations', on)}
    />
  )
}
