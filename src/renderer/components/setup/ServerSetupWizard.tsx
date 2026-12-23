/**
 * Web onboarding / reconfigure wizard for `termul-server` (gh-1105).
 *
 * A fresh `termul-server` boots a minimal setup mode (health + `/setup/*` +
 * this SPA — no app stack). This wizard is the friendly front of it: plain-
 * language questions ("Where can Troupe be reached?" rather than "bind
 * host"), server-provided defaults, and per-field errors inline so nothing
 * is saved until every answer is valid.
 *
 * Two modes share one form:
 * - `setup` — full-screen first run. Defaults come from
 *   `webSetupApi.getStatus()`; submitting runs `validate` (dry run → inline
 *   per-field errors) then `apply`.
 * - `reconfigure` — embedded in Preferences → Server. Current answers come
 *   from `webSetupApi.getServerConfig()` (or the `initial` prop); submitting
 *   runs `validate` then `applyServerConfig`. The Server page is web-only —
 *   a desktop app has no `termul-server` to reconfigure.
 *
 * Mirroring the CLI `onboard` wizard: `allowRemoteWrites` applies only when
 * the bind is `0.0.0.0` (a documented no-op on loopback — switching back
 * resets it to false), and the update-check interval is only asked when an
 * update channel is picked. First run no longer asks for it with a switch
 * (#2840 D15): its last card, "Open Troupe from your phone", decides it.
 * **Set up** keeps devices able to make changes (each new device is still
 * approved once) and opens "Set up remote access" after the restart;
 * **Not now** leaves devices view only. The collapsed "Advanced options" section holds
 * `sessionsDir` / `projectsFile` / `updateIntervalSecs`.
 *
 * A successful apply replies `{host, port, webAuthToken?}` and the server
 * re-execs ~400ms later — the form swaps to {@link RestartingScreen}, which
 * polls the new `/health` and lands the browser on the new origin
 * (`#token=` when a token was issued).
 */

import type {
  ServerSetupAnswers,
  ServerUpdateChannel,
  SetupApplyResponse,
  SetupFieldErrors
} from '@shared/types/server-setup.types'
import { type FormEvent, useEffect, useState } from 'react'
import { AlertTriangle, ChevronDown, Smartphone } from '@/components/icons'
import { REMOTE_ACCESS_COPY } from '@/components/settings/remote-access/remote-access-copy'
import { SettingsDisclosure } from '@/components/settings/SettingsDisclosure'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSelect } from '@/components/settings/SettingsSelect'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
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
import { remotePolicyAdminText, useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { logFrontendError } from '@/lib/log-api'
import { primeServerCapability } from '@/lib/tauri-runtime'
import { DEFAULT_PRIVACY_ANSWERS, type PrivacyAnswers } from '@/lib/telemetry-api'
import { cn } from '@/lib/utils'
import { webSetupApi } from '@/lib/web-setup-api'
import { RestartingScreen } from './RestartingScreen'
import { ServerSetupPrivacy, setupPrivacyBody } from './ServerSetupPrivacy'

export interface ServerSetupWizardProps {
  mode: 'setup' | 'reconfigure'
  /** Pre-filled answers; when given, no fetch is made (test/section seam). */
  initial?: ServerSetupAnswers
  /**
   * Reconfigure only: hide "Let other devices make changes". Settings shows
   * it in Remote access, where it applies live (#2840).
   */
  hideRemoteWrites?: boolean
}

/** The only hosts the server accepts (`BindMode::parse` → `display_host`). */
type BindHost = '127.0.0.1' | '0.0.0.0'

const LOG_SOURCE = 'ServerSetupWizard'

/**
 * Map any accepted host spelling (`localhost`/`loopback`/`all`/`any`, the
 * canonical `127.0.0.1`/`0.0.0.0`) onto the two bind modes — same set
 * `BindMode::parse` accepts on the server. Anything unrecognized resolves to
 * loopback, the safest reading.
 */
export function normalizeSetupHost(host: string): BindHost {
  const h = host.trim().toLowerCase()
  return h === '0.0.0.0' || h === 'all' || h === 'any' ? '0.0.0.0' : '127.0.0.1'
}

/** Coerce raw API answers into the form's normalized shape. */
function normalizeAnswers(answers: ServerSetupAnswers): ServerSetupAnswers {
  const host = normalizeSetupHost(answers.host)
  return {
    ...answers,
    host,
    // CLI parity (`OnboardAnswers::to_server_config`): remote writes only
    // ever applies to a non-loopback bind — a loopback answer keeps `false`.
    allowRemoteWrites: host === '0.0.0.0' ? answers.allowRemoteWrites : false
  }
}

function fieldErrorId(id: string): string {
  return `${id}-error`
}

/** Hint id + error id (when set) for `aria-describedby`. */
function describedBy(...ids: Array<string | false | undefined>): string | undefined {
  const list = ids.filter((id): id is string => typeof id === 'string' && id.length > 0)
  return list.length > 0 ? list.join(' ') : undefined
}

function FieldError({ id, message }: { id: string; message?: string }): React.JSX.Element | null {
  if (!message) return null
  return (
    <p id={id} role="alert" className="text-xs text-destructive">
      {message}
    </p>
  )
}

const CHANNEL_OPTIONS: Array<{ value: 'none' | ServerUpdateChannel; label: string }> = [
  { value: 'none', label: "Don't check for updates" },
  { value: 'stable', label: 'Stable' },
  { value: 'nightly', label: 'Nightly' }
]

const CHANNEL_HINTS: Record<'none' | ServerUpdateChannel, string> = {
  none: 'Troupe will not look for new versions.',
  stable: 'Recommended — finished, tested releases.',
  nightly: 'The very latest changes every day — expect breakage.'
}

export function ServerSetupWizard({
  mode,
  initial,
  hideRemoteWrites = false
}: ServerSetupWizardProps): React.JSX.Element | null {
  const remotePolicy = useServerRemotePolicy()
  const remotePolicyUnresolved = remotePolicy === 'unresolved'
  const remoteWritesLocked = !remotePolicyUnresolved && remotePolicy !== 'unrestricted'
  const remoteAccessOff = remotePolicy === 'off'
  const remotePolicyText = remotePolicyAdminText(remotePolicy)
  const [answers, setAnswers] = useState<ServerSetupAnswers | null>(
    initial ? normalizeAnswers(initial) : null
  )
  const answersHost = answers?.host
  const answersAllowRemoteWrites = answers?.allowRemoteWrites
  const [loading, setLoading] = useState(initial === undefined)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [retry, setRetry] = useState(0)
  const [fieldErrors, setFieldErrors] = useState<SetupFieldErrors>({})
  const [formError, setFormError] = useState<string | null>(null)
  // Why setup mode is running despite a config file being present — the
  // load failure the server reports via `/setup/status` (`configError`).
  const [configError, setConfigError] = useState<string | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [applied, setApplied] = useState<SetupApplyResponse | null>(null)
  // First run: the answers passed the dry run and the last card is showing.
  const [phoneCard, setPhoneCard] = useState(false)
  const [openRemoteSetup, setOpenRemoteSetup] = useState(false)
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [privacy, setPrivacy] = useState<PrivacyAnswers>(DEFAULT_PRIVACY_ANSWERS)

  // Setup mode does not mount the app's boot effects, so prime the capability
  // cache here before rendering policy-dependent controls.
  useEffect(() => {
    primeServerCapability()
  }, [])

  useEffect(() => {
    if (remotePolicyUnresolved || remotePolicy === 'unrestricted' || answersHost === undefined) {
      return
    }
    const host = remoteAccessOff ? '127.0.0.1' : answersHost
    if (answersHost === host && answersAllowRemoteWrites === false) return
    setAnswers((prev) => (prev ? { ...prev, host, allowRemoteWrites: false } : prev))
  }, [remotePolicyUnresolved, remotePolicy, remoteAccessOff, answersHost, answersAllowRemoteWrites])

  // `initial` seeds the form without a fetch; otherwise pull the server-side
  // defaults (setup) or current answers (reconfigure).
  // biome-ignore lint/correctness/useExhaustiveDependencies: retry intentionally re-runs the load (Try again button)
  useEffect(() => {
    if (initial !== undefined) return
    let cancelled = false
    setLoading(true)
    setLoadError(null)
    const fail = (detail: string): void => {
      void logFrontendError({
        level: 'warn',
        source: LOG_SOURCE,
        message: `${mode} answer load failed: ${detail}`
      })
      setLoadError('Could not load the server settings. Check your connection and try again.')
      setLoading(false)
    }
    const seed = (source: ServerSetupAnswers): void => {
      setAnswers(normalizeAnswers(source))
      setLoading(false)
    }
    if (mode === 'setup') {
      void webSetupApi
        .getStatus()
        .then((res) => {
          if (cancelled) return
          if (res.success) {
            if (res.data.configError) {
              setConfigError(res.data.configError)
            }
            seed(res.data.defaults)
          } else {
            fail(`getStatus code ${res.code}`)
          }
        })
        .catch((err) => {
          if (cancelled) return
          fail(err instanceof Error ? err.message : String(err))
        })
    } else {
      void webSetupApi
        .getServerConfig()
        .then((res) => {
          if (cancelled) return
          if (res.success) {
            seed(res.data.config)
          } else {
            fail(`getServerConfig code ${res.code}`)
          }
        })
        .catch((err) => {
          if (cancelled) return
          fail(err instanceof Error ? err.message : String(err))
        })
    }
    return () => {
      cancelled = true
    }
  }, [mode, initial, retry])

  const update = <K extends keyof ServerSetupAnswers & keyof SetupFieldErrors>(
    key: K,
    value: ServerSetupAnswers[K]
  ): void => {
    setAnswers((prev) => (prev ? { ...prev, [key]: value } : prev))
    setFieldErrors((prev) => (prev[key] ? { ...prev, [key]: undefined } : prev))
    setFormError(null)
  }

  const handleHostChange = (value: string): void => {
    const host = normalizeSetupHost(value)
    setAnswers((prev) =>
      prev
        ? {
            ...prev,
            host,
            // Mirror the CLI's conditional ask: remote writes is skipped (a
            // no-op) on loopback, so a stale "on" can't leak into the answers.
            allowRemoteWrites: host === '0.0.0.0' ? prev.allowRemoteWrites : false
          }
        : prev
    )
    setFieldErrors((prev) => ({ ...prev, host: undefined, allowRemoteWrites: undefined }))
    setFormError(null)
  }

  const handleChannelChange = (value: string): void => {
    update('updateChannel', value === 'none' ? null : (value as ServerUpdateChannel))
  }

  /** The answers as submitted: the administrator policy wins over the form. */
  const submittable = (base: ServerSetupAnswers): ServerSetupAnswers => ({
    ...base,
    ...(remoteAccessOff ? { host: '127.0.0.1' as const } : {}),
    ...(remoteWritesLocked ? { allowRemoteWrites: false } : {})
  })

  const applyAnswers = async (submittedAnswers: ServerSetupAnswers): Promise<boolean> => {
    const result =
      mode === 'setup'
        ? await webSetupApi.apply({ ...submittedAnswers, privacy: setupPrivacyBody(privacy) })
        : await webSetupApi.applyServerConfig(submittedAnswers)
    if (!result.success) {
      void logFrontendError({
        level: 'warn',
        source: LOG_SOURCE,
        message: `${mode} apply failed (code ${result.code})`
      })
      setFormError(result.error || 'The server rejected these settings. Try again.')
      return false
    }
    // The server can still refuse at apply time (e.g. a field turned
    // invalid between the dry-run and the submit) — it answers the same
    // `{ok:false, fieldErrors}` verdict, surfaced inline per field.
    if (result.data.ok === false) {
      setFieldErrors(result.data.fieldErrors ?? {})
      return false
    }
    // Boundary log (AGENTS.md): host/port + whether a token was issued —
    // never the token itself.
    void logFrontendError({
      level: 'info',
      source: LOG_SOURCE,
      message: `server setup applied; restarting on ${result.data.host}:${result.data.port} (web auth token ${result.data.webAuthToken ? 'issued' : 'not issued'})`
    })
    setApplied(result.data)
    return true
  }

  const handleSubmit = async (event: FormEvent): Promise<void> => {
    event.preventDefault()
    if (!answers || submitting) return
    setFormError(null)
    if (!Number.isInteger(answers.port) || answers.port < 1 || answers.port > 65535) {
      setFieldErrors((prev) => ({ ...prev, port: 'Enter a whole number between 1 and 65535.' }))
      return
    }
    setSubmitting(true)
    try {
      // First run decides writes on its last card; until then devices view only.
      const submittedAnswers = submittable(
        mode === 'setup' ? { ...answers, allowRemoteWrites: false } : answers
      )
      // The server's dry run reuses the CLI validators — its per-field
      // errors land inline under each control.
      const check = await webSetupApi.validate(submittedAnswers)
      if (!check.success) {
        setFormError('Could not reach the server. Check the connection and try again.')
        return
      }
      if (!check.data.ok) {
        setFieldErrors(check.data.fieldErrors ?? {})
        return
      }
      // First run ends on "Open Troupe from your phone" unless the
      // administrator turned remote access off.
      if (mode === 'setup' && !remoteAccessOff) {
        setPhoneCard(true)
        return
      }
      await applyAnswers(submittedAnswers)
    } finally {
      setSubmitting(false)
    }
  }

  /** The last first-run card: Set up (open the flow after restart) or Not now. */
  const finishFirstRun = async (setUp: boolean): Promise<void> => {
    if (!answers || submitting) return
    setSubmitting(true)
    setFormError(null)
    void logFrontendError({
      level: 'info',
      source: LOG_SOURCE,
      message: `first run: Open Troupe from your phone -> ${setUp ? 'Set up' : 'Not now'}`
    })
    try {
      // Set up: devices may make changes once approved (the flow's default,
      // changeable in its step 2). CLI parity: never on a loopback bind.
      const submittedAnswers = submittable({
        ...answers,
        allowRemoteWrites: setUp && answers.host === '0.0.0.0'
      })
      setOpenRemoteSetup(setUp)
      const ok = await applyAnswers(submittedAnswers)
      if (!ok) setPhoneCard(false)
    } finally {
      setSubmitting(false)
    }
  }

  if (applied) {
    return (
      <RestartingScreen
        host={applied.host}
        port={applied.port}
        webAuthToken={applied.webAuthToken}
        openRemoteAccessSetup={openRemoteSetup}
      />
    )
  }

  const loadingBody = (
    <div className="flex items-center justify-center py-8">
      <Spinner label="Loading server settings" />
    </div>
  )

  const errorBody = (
    <div className="flex flex-col items-center gap-4 py-4 text-center">
      <p role="alert" className="text-sm text-destructive">
        {loadError}
      </p>
      <Button type="button" variant="outline" size="sm" onClick={() => setRetry((n) => n + 1)}>
        Try again
      </Button>
    </div>
  )

  const form =
    answers === null ? null : (
      <>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-setup-host">Where can Troupe be reached?</Label>
          <Select
            value={answers.host}
            onValueChange={handleHostChange}
            disabled={submitting || remoteAccessOff || remotePolicyUnresolved}
          >
            <SelectTrigger
              id="server-setup-host"
              aria-describedby={describedBy(
                'server-setup-host-hint',
                remoteAccessOff && remotePolicyText ? 'server-setup-host-policy' : false,
                fieldErrors.host && fieldErrorId('server-setup-host')
              )}
              aria-invalid={fieldErrors.host ? true : undefined}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="127.0.0.1">Only this computer</SelectItem>
              <SelectItem value="0.0.0.0">Other devices on the network</SelectItem>
            </SelectContent>
          </Select>
          <p id="server-setup-host-hint" className="text-xs text-muted-foreground">
            {answers.host === '0.0.0.0'
              ? 'Phones, tablets and computers that can reach this machine will be able to connect.'
              : 'Safest — nothing else on the network can connect.'}
          </p>
          {remoteAccessOff && remotePolicyText ? (
            <p id="server-setup-host-policy" className="text-xs text-muted-foreground">
              {remotePolicyText}
            </p>
          ) : null}
          <FieldError id={fieldErrorId('server-setup-host')} message={fieldErrors.host} />
        </div>

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-setup-port">Port</Label>
          <Input
            id="server-setup-port"
            type="number"
            inputMode="numeric"
            min={1}
            max={65535}
            value={Number.isFinite(answers.port) ? answers.port : ''}
            onChange={(e) => update('port', e.target.valueAsNumber)}
            disabled={submitting}
            aria-describedby={describedBy(
              'server-setup-port-hint',
              fieldErrors.port && fieldErrorId('server-setup-port')
            )}
            aria-invalid={fieldErrors.port ? true : undefined}
          />
          <p id="server-setup-port-hint" className="text-xs text-muted-foreground">
            The part after the colon in the address — like <span className="font-mono">:8080</span>.
            The default works for most people.
          </p>
          <FieldError id={fieldErrorId('server-setup-port')} message={fieldErrors.port} />
        </div>

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-setup-channel">Updates</Label>
          <Select
            value={answers.updateChannel ?? 'none'}
            onValueChange={handleChannelChange}
            disabled={submitting}
          >
            <SelectTrigger
              id="server-setup-channel"
              aria-describedby={describedBy(
                'server-setup-channel-hint',
                fieldErrors.updateChannel && fieldErrorId('server-setup-channel')
              )}
              aria-invalid={fieldErrors.updateChannel ? true : undefined}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {CHANNEL_OPTIONS.map((option) => (
                <SelectItem key={option.value} value={option.value}>
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <p id="server-setup-channel-hint" className="text-xs text-muted-foreground">
            {CHANNEL_HINTS[answers.updateChannel ?? 'none']}
          </p>
          <FieldError
            id={fieldErrorId('server-setup-channel')}
            message={fieldErrors.updateChannel}
          />
        </div>

        <ServerSetupPrivacy answers={privacy} onChange={setPrivacy} disabled={submitting} />

        <Collapsible open={advancedOpen} onOpenChange={setAdvancedOpen}>
          <CollapsibleTrigger asChild>
            <Button type="button" variant="ghost" size="sm" className="-ml-2 self-start">
              <ChevronDown
                className={cn(
                  'transition-transform duration-150 ease-out',
                  advancedOpen && 'rotate-180'
                )}
              />
              Advanced options
            </Button>
          </CollapsibleTrigger>
          <CollapsibleContent className="flex flex-col gap-4 pt-2">
            <p className="text-xs text-muted-foreground">Most people never need these.</p>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="server-setup-sessions-dir">Folder for terminal data</Label>
              <Input
                id="server-setup-sessions-dir"
                type="text"
                className="font-mono"
                value={answers.sessionsDir}
                onChange={(e) => update('sessionsDir', e.target.value)}
                disabled={submitting}
                aria-describedby={describedBy(
                  'server-setup-sessions-dir-hint',
                  fieldErrors.sessionsDir && fieldErrorId('server-setup-sessions-dir')
                )}
                aria-invalid={fieldErrors.sessionsDir ? true : undefined}
                spellCheck={false}
              />
              <p id="server-setup-sessions-dir-hint" className="text-xs text-muted-foreground">
                Where Troupe keeps terminal sessions.
              </p>
              <FieldError
                id={fieldErrorId('server-setup-sessions-dir')}
                message={fieldErrors.sessionsDir}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="server-setup-projects-file">Projects list file</Label>
              <Input
                id="server-setup-projects-file"
                type="text"
                className="font-mono"
                value={answers.projectsFile}
                onChange={(e) => update('projectsFile', e.target.value)}
                disabled={submitting}
                aria-describedby={describedBy(
                  'server-setup-projects-file-hint',
                  fieldErrors.projectsFile && fieldErrorId('server-setup-projects-file')
                )}
                aria-invalid={fieldErrors.projectsFile ? true : undefined}
                spellCheck={false}
              />
              <p id="server-setup-projects-file-hint" className="text-xs text-muted-foreground">
                Where Troupe stores your project list.
              </p>
              <FieldError
                id={fieldErrorId('server-setup-projects-file')}
                message={fieldErrors.projectsFile}
              />
            </div>
            {answers.updateChannel !== null ? (
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="server-setup-update-interval">How often to check for updates</Label>
                <Input
                  id="server-setup-update-interval"
                  type="number"
                  inputMode="numeric"
                  min={1}
                  value={
                    Number.isFinite(answers.updateIntervalSecs) ? answers.updateIntervalSecs : ''
                  }
                  onChange={(e) => update('updateIntervalSecs', e.target.valueAsNumber)}
                  disabled={submitting}
                  aria-describedby={describedBy(
                    'server-setup-update-interval-hint',
                    fieldErrors.updateIntervalSecs && fieldErrorId('server-setup-update-interval')
                  )}
                  aria-invalid={fieldErrors.updateIntervalSecs ? true : undefined}
                />
                <p id="server-setup-update-interval-hint" className="text-xs text-muted-foreground">
                  Seconds between checks — 21600 is every 6 hours.
                </p>
                <FieldError
                  id={fieldErrorId('server-setup-update-interval')}
                  message={fieldErrors.updateIntervalSecs}
                />
              </div>
            ) : null}
          </CollapsibleContent>
        </Collapsible>

        {formError ? (
          <p role="alert" className="text-sm text-destructive">
            {formError}
          </p>
        ) : null}

        <Button type="submit" disabled={submitting}>
          {submitting ? <Spinner size={16} decorative className="mr-2" /> : null}
          {submitting ? 'Saving…' : mode === 'setup' ? 'Start Troupe' : 'Save and restart'}
        </Button>
      </>
    )

  if (mode === 'setup') {
    return (
      <div className="fixed inset-0 flex flex-col overflow-y-auto overscroll-contain bg-background px-6 pt-[max(2.5rem,env(safe-area-inset-top))] pb-[max(2.5rem,env(safe-area-inset-bottom))]">
        {/* Auto margins center the block while there is room and collapse to 0
            once the content is taller than the viewport, so the top stays
            reachable. The wrapper itself must not be the scroll container:
            `justify-center` on an overflowing flex container clips the top. */}
        <div className="m-auto flex w-full flex-col items-center">
          {loading ? (
            loadingBody
          ) : loadError ? (
            errorBody
          ) : phoneCard ? (
            <PhoneCard
              submitting={submitting}
              error={formError}
              onSetUp={() => void finishFirstRun(true)}
              onNotNow={() => void finishFirstRun(false)}
            />
          ) : (
            <form
              className="flex w-full max-w-md flex-col gap-5"
              aria-label="Set up Troupe"
              noValidate
              onSubmit={(event) => {
                void handleSubmit(event)
              }}
            >
              <div className="flex flex-col gap-1.5 text-center">
                <h1 className="text-lg font-semibold text-foreground">Set up Troupe</h1>
                <p className="text-sm text-muted-foreground">
                  A few questions and you're in — the defaults work for most people.
                </p>
              </div>
              {configError ? (
                <div
                  role="status"
                  className="flex items-start gap-2 rounded-md border border-warning/40 bg-warning/10 px-3 py-2 text-left text-xs text-warning"
                >
                  <AlertTriangle size={14} className="mt-0.5 shrink-0" />
                  <p>
                    A saved server configuration couldn't be used ({configError}). Answer the
                    questions below and Troupe will write a fresh one.
                  </p>
                </div>
              ) : null}
              {form}
            </form>
          )}
        </div>
      </div>
    )
  }

  // Reconfigure: embedded in Settings → About → Server, so it uses the
  // settings rows (label and help left, control right) instead of the
  // stacked first-run form.
  if (loading) return loadingBody
  if (loadError) return errorBody
  if (answers === null) return null
  return (
    <form
      className="flex flex-col gap-3"
      aria-label="Server settings"
      noValidate
      onSubmit={(event) => {
        void handleSubmit(event)
      }}
    >
      <SettingsCard>
        <SettingsRow
          label="Where can Troupe be reached?"
          htmlFor="server-setup-host"
          description={
            <RowHelp id="server-setup-host" error={fieldErrors.host}>
              {answers.host === '0.0.0.0'
                ? 'Phones, tablets and computers that can reach this machine can connect.'
                : 'Safest. Nothing else on the network can connect.'}
              {remoteAccessOff && remotePolicyText ? (
                <span className="mt-0.5 block">{remotePolicyText}</span>
              ) : null}
            </RowHelp>
          }
        >
          <SettingsSelect
            id="server-setup-host"
            options={HOST_OPTIONS}
            value={answers.host}
            onValueChange={handleHostChange}
            disabled={submitting || remoteAccessOff || remotePolicyUnresolved}
            aria-describedby={rowDescribedBy('server-setup-host', fieldErrors.host)}
          />
        </SettingsRow>
        <SettingsRow
          label="Port"
          htmlFor="server-setup-port"
          description={
            <RowHelp id="server-setup-port" error={fieldErrors.port}>
              The part after the colon in the address, like <span className="font-mono">:8080</span>
              .
            </RowHelp>
          }
        >
          <Input
            id="server-setup-port"
            type="number"
            inputMode="numeric"
            min={1}
            max={65535}
            className={ROW_INPUT_CLASS}
            value={Number.isFinite(answers.port) ? answers.port : ''}
            onChange={(e) => update('port', e.target.valueAsNumber)}
            disabled={submitting}
            aria-describedby={rowDescribedBy('server-setup-port', fieldErrors.port)}
            aria-invalid={fieldErrors.port ? true : undefined}
          />
        </SettingsRow>
        {answers.host === '0.0.0.0' && !hideRemoteWrites ? (
          <SettingsRow
            layout="inline"
            label="Let other devices make changes"
            htmlFor="server-setup-remote-writes"
            disabled={remoteWritesLocked || remotePolicyUnresolved}
            description={
              <RowHelp id="server-setup-remote-writes" error={fieldErrors.allowRemoteWrites}>
                Off: other devices can watch terminals and browse files, but can't type or edit.
                {remotePolicyText ? <span className="mt-0.5 block">{remotePolicyText}</span> : null}
              </RowHelp>
            }
          >
            <Switch
              id="server-setup-remote-writes"
              checked={remoteWritesLocked ? false : answers.allowRemoteWrites}
              onCheckedChange={(checked) => update('allowRemoteWrites', checked)}
              disabled={submitting || remoteWritesLocked || remotePolicyUnresolved}
              aria-describedby={rowDescribedBy(
                'server-setup-remote-writes',
                fieldErrors.allowRemoteWrites
              )}
              aria-invalid={fieldErrors.allowRemoteWrites ? true : undefined}
            />
          </SettingsRow>
        ) : null}
        <SettingsRow
          label="Updates"
          htmlFor="server-setup-channel"
          description={
            <RowHelp id="server-setup-channel" error={fieldErrors.updateChannel}>
              {CHANNEL_HINTS[answers.updateChannel ?? 'none']}
            </RowHelp>
          }
        >
          <SettingsSelect
            id="server-setup-channel"
            options={CHANNEL_OPTIONS}
            value={answers.updateChannel ?? 'none'}
            onValueChange={handleChannelChange}
            disabled={submitting}
            aria-describedby={rowDescribedBy('server-setup-channel', fieldErrors.updateChannel)}
          />
        </SettingsRow>
      </SettingsCard>

      <SettingsDisclosure
        title="Advanced"
        summary="Where the server keeps terminal data and the project list."
        layout="stacked"
        open={advancedOpen}
        onOpenChange={setAdvancedOpen}
      >
        <SettingsRow
          layout="stacked"
          label="Folder for terminal data"
          htmlFor="server-setup-sessions-dir"
          description={
            <RowHelp id="server-setup-sessions-dir" error={fieldErrors.sessionsDir}>
              Where Troupe keeps terminal sessions.
            </RowHelp>
          }
        >
          <Input
            id="server-setup-sessions-dir"
            type="text"
            className={cn(ROW_INPUT_CLASS, 'w-full font-mono @[35rem]:w-full')}
            value={answers.sessionsDir}
            onChange={(e) => update('sessionsDir', e.target.value)}
            disabled={submitting}
            aria-describedby={rowDescribedBy('server-setup-sessions-dir', fieldErrors.sessionsDir)}
            aria-invalid={fieldErrors.sessionsDir ? true : undefined}
            spellCheck={false}
          />
        </SettingsRow>
        <SettingsRow
          layout="stacked"
          label="Projects list file"
          htmlFor="server-setup-projects-file"
          description={
            <RowHelp id="server-setup-projects-file" error={fieldErrors.projectsFile}>
              Where Troupe stores your project list.
            </RowHelp>
          }
        >
          <Input
            id="server-setup-projects-file"
            type="text"
            className={cn(ROW_INPUT_CLASS, 'w-full font-mono @[35rem]:w-full')}
            value={answers.projectsFile}
            onChange={(e) => update('projectsFile', e.target.value)}
            disabled={submitting}
            aria-describedby={rowDescribedBy(
              'server-setup-projects-file',
              fieldErrors.projectsFile
            )}
            aria-invalid={fieldErrors.projectsFile ? true : undefined}
            spellCheck={false}
          />
        </SettingsRow>
        {answers.updateChannel !== null ? (
          <SettingsRow
            label="How often to check for updates"
            htmlFor="server-setup-update-interval"
            description={
              <RowHelp id="server-setup-update-interval" error={fieldErrors.updateIntervalSecs}>
                Seconds between checks. 21600 is every 6 hours.
              </RowHelp>
            }
          >
            <Input
              id="server-setup-update-interval"
              type="number"
              inputMode="numeric"
              min={1}
              className={ROW_INPUT_CLASS}
              value={Number.isFinite(answers.updateIntervalSecs) ? answers.updateIntervalSecs : ''}
              onChange={(e) => update('updateIntervalSecs', e.target.valueAsNumber)}
              disabled={submitting}
              aria-describedby={rowDescribedBy(
                'server-setup-update-interval',
                fieldErrors.updateIntervalSecs
              )}
              aria-invalid={fieldErrors.updateIntervalSecs ? true : undefined}
            />
          </SettingsRow>
        ) : null}
      </SettingsDisclosure>

      <div className="flex items-center justify-end gap-3">
        {formError ? (
          <p role="alert" className="min-w-0 flex-1 text-xs text-destructive">
            {formError}
          </p>
        ) : null}
        <Button type="submit" size="xs" disabled={submitting}>
          {submitting ? <Spinner size={12} decorative /> : null}
          {submitting ? 'Saving…' : 'Save and restart'}
        </Button>
      </div>
    </form>
  )
}

/** A settings text field: 32px, full width when narrow, 240px beside the label. */
const ROW_INPUT_CLASS = 'h-8 w-full text-xs md:text-xs pointer-coarse:text-base @[35rem]:w-60'

const HOST_OPTIONS = [
  { value: '127.0.0.1', label: 'Only this computer' },
  { value: '0.0.0.0', label: 'Other devices on the network' }
] as const

/** The row's description id plus its error id (when set), for `aria-describedby`. */
function rowDescribedBy(id: string, error: string | undefined): string | undefined {
  return describedBy(settingsDescriptionId(id), error ? fieldErrorId(id) : undefined)
}

/** A row's help line, with the field's error under it. */
function RowHelp({
  id,
  error,
  children
}: {
  id: string
  error?: string
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <>
      {children}
      {error ? (
        <span id={fieldErrorId(id)} role="alert" className="mt-0.5 block text-destructive">
          {error}
        </span>
      ) : null}
    </>
  )
}

/**
 * The last first-run card (#2840 spec section 3.1, D15): "Open Troupe from
 * your phone", with **Set up** and **Not now**. It replaces the "Let other
 * devices make changes" switch, so access is decided in one place.
 */
function PhoneCard({
  submitting,
  error,
  onSetUp,
  onNotNow
}: {
  submitting: boolean
  error: string | null
  onSetUp: () => void
  onNotNow: () => void
}): React.JSX.Element {
  return (
    <section
      aria-labelledby="first-run-phone-title"
      data-testid="first-run-phone-card"
      className="flex w-full max-w-md flex-col gap-4 rounded-xl bg-card p-5 ring-[0.5px] ring-border"
    >
      <div className="flex items-start gap-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-muted-foreground">
          <Smartphone size={16} aria-hidden="true" />
        </span>
        <div className="flex min-w-0 flex-col gap-1">
          <h1 id="first-run-phone-title" className="text-base font-semibold text-foreground">
            {REMOTE_ACCESS_COPY['firstRun.phone.title']}
          </h1>
          <p className="text-sm text-muted-foreground">
            {REMOTE_ACCESS_COPY['firstRun.phone.body']}
          </p>
        </div>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <div className="flex flex-col-reverse gap-2 sm:flex-row sm:justify-end">
        <Button
          type="button"
          variant="ghost"
          className="pointer-coarse:min-h-11"
          disabled={submitting}
          onClick={onNotNow}
        >
          {REMOTE_ACCESS_COPY['firstRun.phone.notNow']}
        </Button>
        <Button
          type="button"
          className="pointer-coarse:min-h-11"
          disabled={submitting}
          onClick={onSetUp}
        >
          {submitting ? <Spinner size={14} decorative /> : null}
          {REMOTE_ACCESS_COPY['firstRun.phone.setUp']}
        </Button>
      </div>
    </section>
  )
}
