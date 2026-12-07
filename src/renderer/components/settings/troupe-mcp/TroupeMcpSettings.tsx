import type { TroupeMcpStatus } from '@shared/types/troupe-mcp.types'
import { useState } from 'react'
import { CheckCircle2, Copy } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useTroupeMcp } from '@/hooks/use-troupe-mcp'
import { serverBase } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { SettingsCard, SettingsGroup } from '../SettingsGroup'
import { useSettingsSectionVisible } from '../SettingsLayout'
import { SettingsNotice } from '../SettingsNotice'
import { SettingsSwitchRow } from '../SettingsSwitchRow'
import { TroupeMcpClients } from './TroupeMcpClients'
import {
  clientsSummary,
  clockTime,
  connectPrompt,
  TROUPE_MCP_ANCHORS,
  verifiedCall,
  WORKS_WITH
} from './troupe-mcp-copy'

/** Where an AI app reaches Troupe MCP from the device showing this page. */
export function endpointUrl(status: TroupeMcpStatus, here: boolean): string | null {
  if (here) {
    return status.local?.port ? `http://127.0.0.1:${status.local.port}${status.path}` : null
  }
  const base = serverBase()
  return base ? `${base}${status.path}` : null
}

function useCopy(): [string | null, (key: string, text: string) => Promise<void>] {
  const [copied, setCopied] = useState<string | null>(null)
  const copy = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      setCopied(key)
      window.setTimeout(() => setCopied((current) => (current === key ? null : current)), 2000)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'troupe-mcp-settings',
        message: `copy ${key} failed: ${error instanceof Error ? error.name : 'unknown'}`
      })
    }
  }
  return [copied, copy]
}

function EndpointCard({
  status,
  here,
  unreachable,
  copied,
  onCopy
}: {
  status: TroupeMcpStatus
  here: boolean
  unreachable: boolean
  copied: string | null
  onCopy: (key: string, text: string) => void
}): React.JSX.Element {
  const url = endpointUrl(status, here)
  const listening = !unreachable && status.enabled && url !== null
  const failed = here ? status.local?.error : null
  return (
    <SettingsCard id={TROUPE_MCP_ANCHORS.endpoint}>
      <div className="flex items-center gap-3 px-4 py-3">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex items-center gap-1.5 text-sm text-foreground">
            <span
              aria-hidden="true"
              className={
                listening
                  ? 'size-1.5 rounded-full bg-success'
                  : 'size-1.5 rounded-full bg-muted-foreground'
              }
            />
            {unreachable
              ? 'Server unreachable'
              : !status.enabled
                ? 'Off'
                : failed
                  ? 'Not listening'
                  : here
                    ? 'Listening on this computer'
                    : 'Listening on this server'}
          </span>
          {url && (
            <span className="truncate font-mono text-xs text-secondary-foreground">{url}</span>
          )}
          {status.enabled && here && status.local?.fellBack && (
            <span className="text-xs text-muted-foreground">
              Port {status.port} was in use, so Troupe picked the next free one.
            </span>
          )}
        </div>
        {url && (
          <Button variant="secondary" size="xs" onClick={() => onCopy('url', url)}>
            {copied === 'url' ? 'Copied' : 'Copy URL'}
          </Button>
        )}
      </div>
      {status.enabled && failed && (
        <div className="px-4 py-3">
          <SettingsNotice tone="danger">{failed}</SettingsNotice>
        </div>
      )}
    </SettingsCard>
  )
}

function ConnectCard({
  status,
  here,
  copied,
  onCopy
}: {
  status: TroupeMcpStatus
  here: boolean
  copied: string | null
  onCopy: (key: string, text: string) => void
}): React.JSX.Element {
  // No prompt while off: it would point an AI at a listener that is not running.
  const command = here && status.enabled ? status.local?.helperCommand : null
  const url = status.enabled ? endpointUrl(status, here) : null
  const prompt = command
    ? connectPrompt({ kind: 'local', command })
    : url
      ? connectPrompt({ kind: 'remote', url })
      : null
  const verified = verifiedCall(status.activity)
  return (
    <SettingsCard id={TROUPE_MCP_ANCHORS.connect}>
      <div className="flex flex-col gap-3 px-4 py-3">
        <div className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
          <span>Works with</span>
          {WORKS_WITH.map((app) => (
            <span key={app} className="rounded-sm bg-muted px-1.5 py-0.5 text-secondary-foreground">
              {app}
            </span>
          ))}
          <span>and any MCP app</span>
        </div>
        {prompt ? (
          <>
            <pre className="whitespace-pre-wrap rounded-md border-[0.5px] border-border bg-background px-3 py-2.5 font-mono text-xs leading-relaxed text-foreground">
              {prompt}
            </pre>
            <div className="flex flex-wrap items-center gap-3">
              <Button size="xs" onClick={() => onCopy('prompt', prompt)}>
                <Copy size={14} />
                {copied === 'prompt' ? 'Copied' : 'Copy prompt'}
              </Button>
              <span className="text-xs text-muted-foreground">
                {command
                  ? 'Paste it into any AI. No token inside: the helper finds it on this computer.'
                  : 'The token stays out of the prompt. Ask the host owner for it.'}
              </span>
            </div>
          </>
        ) : (
          <p className="text-xs text-muted-foreground">
            Turn on Troupe MCP to get the prompt for your AI.
          </p>
        )}
      </div>
      {verified && (
        <div className="flex items-start gap-2 px-4 py-3">
          <CheckCircle2 size={14} className="mt-0.5 shrink-0 text-success" aria-hidden="true" />
          <div className="flex flex-col gap-0.5 text-xs">
            <span className="text-foreground">
              Verified · {verified.clientName} listed your projects at {clockTime(verified.atMs)}
            </span>
            <span className="text-muted-foreground">
              Shown once a connected AI lists your projects through Troupe MCP.
            </span>
          </div>
        </div>
      )}
    </SettingsCard>
  )
}

/** Settings → Troupe MCP: let other AI apps start and follow chats in Troupe. */
export function TroupeMcpSettings(): React.JSX.Element {
  const { status, error, unreachable, saving, viewOnly, update, forget, reload } = useTroupeMcp(
    useSettingsSectionVisible()
  )
  const [copied, copy] = useCopy()

  if (!status) {
    return error ? (
      <SettingsNotice
        tone="danger"
        action={
          <Button variant="secondary" size="xs" onClick={() => void reload()}>
            Try again
          </Button>
        }
      >
        {error}
      </SettingsNotice>
    ) : (
      <div className="flex items-center gap-2 text-xs text-muted-foreground" role="status">
        <Spinner size={14} decorative />
        Loading Troupe MCP…
      </div>
    )
  }

  const here = status.sameComputer
  const locked = viewOnly || saving
  const summary = clientsSummary(status.clients)
  return (
    <div className="flex flex-col gap-8">
      {viewOnly && (
        <SettingsNotice>
          View only on this device. You can see which AI is connected and what it did. Turning
          Troupe MCP on or off and its permissions stay with the host owner.
        </SettingsNotice>
      )}
      {error && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            unreachable ? (
              <Button variant="secondary" size="xs" onClick={() => void reload()}>
                Try again
              </Button>
            ) : undefined
          }
        >
          {error}
        </SettingsNotice>
      )}
      {status.notSaved && (
        <SettingsNotice
          tone="warning"
          action={
            viewOnly ? undefined : (
              <Button
                variant="secondary"
                size="xs"
                disabled={saving}
                // An empty change: the host saves the settings in effect, so a
                // stale page cannot send back values changed since its last read.
                onClick={() => void update({})}
              >
                Save again
              </Button>
            )
          }
        >
          These settings are in effect but were not saved, so they reset when Troupe restarts:{' '}
          {status.notSaved}
        </SettingsNotice>
      )}
      <SettingsGroup title="Troupe MCP">
        <SettingsCard>
          <SettingsSwitchRow
            id={TROUPE_MCP_ANCHORS.enabled}
            label="Let other AI apps use Troupe"
            description="Claude Code, Cursor, Codex, ChatGPT and other AI apps can start and watch chats here. Not the same as MCP servers, which are tools Troupe's own agents use."
            checked={status.enabled}
            disabled={locked}
            onToggle={(enabled) => void update({ enabled })}
          />
        </SettingsCard>
      </SettingsGroup>
      <SettingsGroup
        title="Endpoint"
        meta={here ? `Local only · port ${status.local?.port ?? status.port}` : 'This server'}
      >
        <EndpointCard
          status={status}
          here={here}
          unreachable={unreachable}
          copied={copied}
          onCopy={copy}
        />
      </SettingsGroup>
      <SettingsGroup title="Permissions" meta="What connected AI may decide for you">
        <SettingsCard>
          <SettingsSwitchRow
            id={TROUPE_MCP_ANCHORS.approvals}
            label="Let connected AI answer permission requests"
            description="When an agent asks to edit files or run a command, a connected AI can answer. Off: you answer every request in Troupe."
            checked={status.allowApprovals}
            disabled={locked}
            onToggle={(allowApprovals) => void update({ allowApprovals })}
          />
        </SettingsCard>
      </SettingsGroup>
      <SettingsGroup title="Connected AI" meta={summary ?? undefined}>
        <SettingsCard id={TROUPE_MCP_ANCHORS.clients}>
          <TroupeMcpClients
            clients={status.clients}
            activity={status.activity}
            enabled={status.enabled}
            canChange={!viewOnly}
            onForget={(clientId) => void forget(clientId)}
          />
        </SettingsCard>
      </SettingsGroup>
      <SettingsGroup
        title="Connect your AI"
        meta="One prompt for every AI. Paste it, and the AI connects and checks itself."
      >
        <ConnectCard status={status} here={here} copied={copied} onCopy={copy} />
      </SettingsGroup>
    </div>
  )
}
