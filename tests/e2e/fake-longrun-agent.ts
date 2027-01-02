/**
 * Fake ACP agent for E2E: streams `agent_message_chunk` session updates at a
 * fixed rate for DURATION_SEC (default 300), then completes the prompt with
 * `stopReason: 'end_turn'`. Deterministic, no network, no LLM.
 *
 * Wire behavior mirrors what termul-server's ACP client sends:
 * - `initialize` → advertise `loadSession` (persistent) so reopen flows work.
 * - `session/new` → mint a fresh session id (server registers it).
 * - `session/prompt` → hold the request open, stream chunks, reply once done.
 *   Multiple sessions can run CONCURRENT turns (each with its own timer
 *   state) — a real agent multiplexes sessions the same way.
 * - `session/load` / `session/resume` → accept (reopen flows round-trip).
 * - `session/cancel` → finish the session's in-flight prompt as cancelled.
 *   The server sends this as a JSON-RPC NOTIFICATION (no id) — the reply
 *   only goes out when an id is present.
 *
 * Env knobs (validated: a malformed value falls back to the default rather
 * than yielding NaN, which would make the duration comparison never fire):
 * - DURATION_SEC (default 300): turn length.
 * - RATE (default 1): chunks per second per session. The timer floor of
 *   100ms caps the effective rate at 10/s — higher values behave as 10.
 * - CHUNK_CHARS (default 200): text length per chunk.
 * - WIRE_LOG: when set, every inbound line is appended to that file (via
 *   stderr-style fs append; useful for debugging protocol mismatches).
 * - ASKED_LOG: when set, each prompt adds a line to that file, so a drive
 *   knows who was asked: `home` is the folder its session works in, which is a
 *   crew member's own, `text` the prompt without what the host added, `told`
 *   the blocks the host added, `hears` and `stepsIn` how it asked in a group
 *   (`fake-group-turns.ts`).
 *
 * Prompt markers (crash-recovery suite): `[DURATION:n]` overrides the turn
 * length for that prompt, and `[CRASH]`/`[CRASH:<seconds>]` makes the agent
 * process exit(1) that many seconds after accepting the prompt — but ONLY
 * while the crash is armed (one-shot `CRASH_ARM_FILE`, consumed on use):
 * the host re-sends the persisted open user turn verbatim when a dead chat
 * is reopened, and a real crash is a process accident, not a property of
 * the prompt text. The default 0.4s lands before the first 1s chunk tick,
 * so the persisted transcript ends on the user bubble.
 *
 * Prompt markers (elicitation suite): `[ELICIT]` makes the agent issue an
 * ACP `elicitation/create` request to the client (agent→client JSON-RPC
 * request — the only outbound request this fake makes) with the Devin
 * `ask_user_question` wire shape captured for GH-935: form mode, a `q0`
 * single-select (`oneOf` titled options), a `q1` multi-select
 * (`items.anyOf` titled options), and `_meta["cognition.ai/allowOther"]`.
 * The turn then holds open WITHOUT streaming until the client's response
 * arrives; the verbatim result is echoed into the transcript as
 * `ELICIT_ANSWER=<json>` in an `agent_message_chunk` so specs parse the
 * real wire response back, and the prompt resolves `end_turn`.
 *
 * Prompt marker (mobile-overlay-back-stack suite): `[RICH]` answers with one
 * short turn that carries the content the chat's own overlays hang off — an
 * external markdown link (link-safety confirm), an inline image (lightbox)
 * and a subagent tool call (details dialog) — then ends it at once.
 *
 * `[REPLY:<chars>]` (chat-minimize-gap suite): answers with one reply of
 * `<chars>` characters of wrapping prose, then ends the turn at once. The
 * reply closes with `Replied to: <prompt text>` so a spec can tell turns apart.
 *
 * `[PERMISSION]` (mobile shell suites): right after accepting the prompt the
 * agent asks the host for a tool permission (`session/request_permission`)
 * and leaves it unanswered, so the chat shows a pending approval — "needs
 * you" — until a person answers it (the host keeps it through disconnects).
 * The turn keeps streaming.
 *
 * Composer fixture (mobile-composer-row suite, additive): a `session/new`
 * whose cwd contains `composer-row-e2e` advertises two modes plus a model and
 * a thought-level config option (so the composer toolbar has every chip), and
 * answers `session/set_config_option` for them. A `[USAGE]` prompt marker
 * reports a baseline and a grown context-window snapshot (with a reported
 * cost) so the context ring appears. Any other cwd or prompt behaves as before.
 *
 * Prompt markers (mobile chat dock suite), both applied right after the
 * prompt is accepted; the turn then streams as usual:
 * - `[DOCK]` pushes a 5-entry plan (3 completed) and three completed edit
 *   tool calls (src/auth.ts +10, src/session.ts +4, src/token.ts +3 -2:
 *   +17 -2 in total): the content of the chat dock's plan bar and the
 *   status pill's changed files.
 * - `[ASK:permission]`, `[ASK:permission-none]` (a request with no
 *   options), `[ASK:question]` or `[ASK:elicitation]` sends the matching
 *   agent-to-client request. When the client answers, the agent streams one
 *   chunk `[ANSWERED <kind> <outcome>]` (outcome: the chosen optionId, the
 *   chosen values, the elicitation action, or `cancelled`).
 * - `[ASK:permission-read]` asks for the agent's own file tool instead, to
 *   read ROLE.md in the session's folder. The host knows that tool as
 *   harmless, so enough yeses make it offer a rule (Crew live E2E).
 *
 * Mobile approval edge states suite (additive): every `[ASK:<kind>]` accepts
 * an optional delay, `[ASK:<kind>:<seconds>]`, so the request can reach a chat
 * that is no longer on screen. `[ASK:elicitation-boolean]` sends a form with a
 * REQUIRED boolean `confirm` and an optional boolean `notify`; its answer
 * chunk lists the content the client sent, as
 * `[ANSWERED elicitation-boolean accept confirm=false]` (`notify` is absent
 * when the client left it out).
 *
 * `[SUBAGENTS]` / `[SUBAGENTS:<seconds>]` (subagent status QA, default 20 s):
 * two subagents work for the whole turn, then the turn ends. The wire form
 * follows the host's `initialize`:
 * - Without `clientCapabilities.subagents` (legacy Claude): two background
 *   `Agent` calls complete at once with an `async_launched` receipt, and the
 *   subagents' tool calls and text carry `_meta.claudeCode.parentToolUseId`.
 * - With it (Claude 0.78 native form): `subagent_spawned` on the chat, the
 *   subagents' traffic under their own session ids, and a
 *   `subagent_state_update` when each one ends (the first at about 45 %).
 *
 * `[BG_TAIL:<seconds>]` with `[SUBAGENTS]`: the RFD subagent form (Claude
 * 0.90+), sent whether or not the host advertised the capability (the host
 * routes subagent updates from any agent). Each subagent is announced with
 * `subagent_update` (title, description, `capabilities.cancel`, state
 * `running`) on the chat, works under its own session id, and keeps working
 * after the turn ends at `n` seconds. `<seconds>` after that, each reports
 * `subagent_update` state `idle` (`stopReason: end_turn`, with usage).
 * `session/cancel` with a subagent's session id stops only that subagent: it
 * reports `idle` (`stopReason: cancelled`) and clears `capabilities.cancel`.
 *
 * Prompt markers (background work and sub-agent starts, additive — several
 * can share one prompt; the turn ends at once and the work outlives it):
 * - `[BG_SHELL:<seconds>]` (Claude `run_in_background`): a `tool_call`
 *   (kind `execute`) whose `_meta.terminal_info` names a terminal, then a
 *   `tool_call_update` with a final status and NO `terminal_exit` — the
 *   host reads that as a command left running. `<seconds>` after the turn
 *   ends, a `tool_call_update` carrying `_meta.terminal_exit` ends it.
 * - `[BG_OPEN:<seconds>]` (Codex/Droid): a `tool_call` left `in_progress`
 *   when the turn ends keeps running; a `tool_call_update` with a final
 *   status arrives `<seconds>` later and ends it.
 * - `[UNPROMPTED:<seconds>]`: `<seconds>` after `end_turn`, a plain
 *   `agent_message_chunk` on the session — agent work outside a prompt
 *   turn, which fires the host's `agent_working`.
 * - `[SPAWN:<agentId>:<task>]` calls the host's own `troupe` stdio MCP
 *   server (kept from `session/new`'s `params.mcpServers`): spawns it,
 *   runs the `initialize` handshake and `tools/call` `subagent_start` with
 *   `{agent, task, workspace: "shared"}`, then writes the tool result JSON
 *   into an `agent_message_chunk`. `<task>` may itself carry markers
 *   (e.g. `[SPAWN:fake-longrun:[DURATION:6]]`), which the spawned child
 *   fake agent runs.
 *
 * `[HANDOFF:<memberId>:<message>]` (Crew hand-offs, only in a crew member's
 * chat): calls the host's `crew_hand_off` with `{to, title: "E2E hand-off",
 * message}` through the same `troupe` server, writes
 * `HANDOFF_RESULT=<tool result JSON>` into an `agent_message_chunk`, and ends
 * the turn. Several markers in one prompt are called in order. `<message>`
 * may carry markers of its own, also another HANDOFF: the member that gets it
 * runs them.
 *
 * `[NEXT:<markers>]`: HANDOFF markers that run in the session's next prompt,
 * whatever that one says. So a member can hand off once more in the turn in
 * which it reads the answers.
 *
 * `[ELSEWHERE]`: answers with the lines the host told a crew member of what it
 * did in its other chats (`<troupe-elsewhere>`), or `Nothing elsewhere.`, and
 * ends the turn at once.
 *
 * `[LOOK_BACK:<where>]` (only in a crew member's chat): calls the host's
 * `crew_look_back` with `{where}` and answers `Looked back: <n> found.`, not
 * with the words, which other members' prompts would quote.
 *
 * `[SUGGEST:<name>]` (only in a crew member's chat): calls the host's
 * `crew_routine_propose` with a routine of that name, Fridays at 17:00, says
 * that it waits under the answer, and ends the turn.
 *
 * `[TEAM:<name>,<name>]` or `[TEAM:<name>,<name>:<group>]` (only in a crew member's
 * chat): calls the host's `crew_team_propose` with these people and a group that the
 * member leads, and ends the turn. The turn after the user's yes needs no marker. See
 * `fake-team-turns.ts`.
 *
 * `[REMEMBER:<words>]`: appends `<words>` as a note to `MEMORY.md` in the
 * session's folder, as a crew member's own tools would, and ends the turn.
 *
 * `[JOB:<name>]`, `[LEARN:<name>]`, `[FOLLOW:<name>]` (only in a crew member's
 * chat): a job the member goes on with until it is done, and its skills, see
 * `fake-crew-turns.ts`. The rounds the host begins need no marker.
 *
 * `[TOLD:<words>]`: answers whether `<words>` stood in anything the host added to
 * a prompt of this session since the agent started, and ends the turn at once.
 *
 * A crew member with the apps Mail and Bank (Crew live E2E, journey `check`) sends
 * mails and money with them after words of the message, without a marker, and asks
 * for each call as Claude's adapter does, or as Codex's with ASKS_LIKE=codex. See
 * `fake-check-turns.ts`. What a person writes from the phone (journey `phone`) is
 * found by its words too, see `fake-phone-turns.ts`, and so is what a member makes
 * (journey `made`), see `fake-made-turns.ts`.
 *
 * `[FAIL]` (only in a crew member's chat): the prompt ends with an error. When the
 * host says that the member tries it again, it ends well instead.
 *
 * A crew member that hears a message to its group which names nobody decides first
 * whether it answers, and passes when it does not, see `fake-group-turns.ts`.
 *
 * No marker counts inside a `<troupe-…>…</troupe-…>` block. The host writes
 * those, and they quote what others wrote, with the markers of earlier prompts.
 */

import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { appendFileSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { type AsksLike, type CheckStep, checkTurn, runCheckTurn } from './fake-check-turns'
import { type CrewTurn, crewTurn, hostBlocks, toldOf } from './fake-crew-turns'
import { type Choice, choiceOf, heardAs, PASS, reactsWith } from './fake-group-turns'
import { madeTurn, writeLikeClaude } from './fake-made-turns'
import { phoneTurn } from './fake-phone-turns'
import { afterTheYes, teamSays, teamTurn } from './fake-team-turns'

type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue }
interface JsonRpcMessage {
  jsonrpc: string
  id?: number | string
  method?: string
  params?: JsonValue
  /** Set on RESPONSES to our outbound requests (elicitation/create). */
  result?: JsonValue
  error?: JsonValue
}

function envNumber(name: string, fallback: number): number {
  const raw = Number(process.env[name])
  return Number.isFinite(raw) && raw > 0 ? raw : fallback
}

const DURATION_SEC = envNumber('DURATION_SEC', 300)
const RATE = envNumber('RATE', 1)
const CHUNK_CHARS = envNumber('CHUNK_CHARS', 200)

const WIRE_LOG = process.env.WIRE_LOG ?? ''
const wireLog = (line: string): void => {
  if (!WIRE_LOG) return
  try {
    appendFileSync(WIRE_LOG, `${line}\n`)
  } catch {
    /* best effort */
  }
}

const ASKED_LOG = process.env.ASKED_LOG ?? ''

const write = (line: string): void => {
  wireLog(`OUT: ${line}`)
  process.stdout.write(`${line}\n`)
}
const notify = (method: string, params: JsonValue): void => {
  write(JSON.stringify({ jsonrpc: '2.0', method, params }))
}
const respond = (id: number | string | undefined, result: JsonValue): void => {
  write(JSON.stringify({ jsonrpc: '2.0', id, result }))
}
const respondError = (id: number | string | undefined, code: number, message: string): void => {
  write(JSON.stringify({ jsonrpc: '2.0', id, error: { code, message } }))
}

interface InFlight {
  id: number | string
  sessionId: string
  startedAt: number
  chunks: number
  /** Per-prompt override from a `[DURATION:n]` marker, else DURATION_SEC. */
  durationSec?: number
  /**
   * `[ELICIT]` turns hold open on the client's `elicitation/create`
   * response — they never stream tick chunks and never hit the duration
   * timer (the response itself ends the turn).
   */
  awaitingElicitation?: boolean
  /** `[SUBAGENTS]` turns run on their own timers, not the chunk clock. */
  scripted?: boolean
  /** Nothing was said yet, so a cancel says nothing either. */
  silent?: boolean
}

/** What the host adds for the agent only. */
const HOST_BLOCK = /<(troupe-[a-z-]+)\b[^>]*>[\s\S]*?<\/\1>/gi
/** What a crew member did in its other chats. */
const ELSEWHERE_BLOCK = /<troupe-elsewhere>([\s\S]*?)<\/troupe-elsewhere>/g

/** The prompt without what the host added. */
function promptText(prompt: JsonValue | undefined): string {
  return wholePromptText(prompt).replace(HOST_BLOCK, '')
}

/** The lines of the block about other chats, as the host wrote them. */
function toldOfElsewhere(prompt: JsonValue | undefined): string {
  const blocks = [...wholePromptText(prompt).matchAll(ELSEWHERE_BLOCK)]
  const lines = blocks.flatMap((block) => block[1].split('\n'))
  return lines.filter((line) => line.startsWith('- ')).join('\n')
}

function wholePromptText(prompt: JsonValue | undefined): string {
  if (!Array.isArray(prompt)) return ''
  return prompt
    .map((block) =>
      block !== null && typeof block === 'object' && 'text' in block ? String(block.text ?? '') : ''
    )
    .join('\n')
}

/**
 * Crash delay (seconds) when the prompt text carries a `[CRASH[:n]]`
 * marker, else null. ACP `session/prompt` params carry `prompt` as an
 * array of content blocks (`{ type: 'text', text }`).
 */
function crashAfterSeconds(prompt: JsonValue | undefined): number | null {
  const match = /\[CRASH(?::(\d+(?:\.\d+)?))?\]/.exec(promptText(prompt))
  if (!match) return null
  return match[1] ? Number(match[1]) : 0.4
}

/**
 * Per-turn duration override from a `[DURATION:n]` marker — a test that
 * needs the turn to END (close-after-finish paths) can't wait the default
 * 300s.
 */
function durationSeconds(prompt: JsonValue | undefined): number | undefined {
  const match = /\[DURATION:(\d+(?:\.\d+)?)\]/.exec(promptText(prompt))
  return match ? Number(match[1]) : undefined
}

/** `[ELICIT]` marker: issue an `elicitation/create` request mid-turn. */
function elicitationRequested(prompt: JsonValue | undefined): boolean {
  return /\[ELICIT\]/.test(promptText(prompt))
}

/**
 * The two-question `requestedSchema` Devin sends for `ask_user_question`,
 * captured live for GH-935 (verbatim): `q0` is a single-select string
 * property with titled `oneOf` options, `q1` a multi-select array property
 * with titled `items.anyOf` options. Both are `required` — unanswered
 * questions come back omitted from `content` (skipped), not errors.
 */
const ELICIT_SCHEMA: JsonValue = {
  type: 'object',
  required: ['q0', 'q1'],
  properties: {
    q0: {
      type: 'string',
      title: 'Color',
      description: 'Which color should I use?',
      oneOf: [
        { const: 'Red', title: 'Use the red color' },
        { const: 'Blue', title: 'Use the blue color' }
      ]
    },
    q1: {
      type: 'array',
      title: 'Features',
      description: 'Which features should I enable?',
      minItems: 1,
      items: {
        anyOf: [
          { const: 'Logging', title: 'Enable logging' },
          { const: 'Tracing', title: 'Enable tracing' }
        ]
      }
    }
  }
}

/** A 1x1 PNG: small enough to inline, real enough for the browser to decode. */
const TINY_PNG_BASE64 =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='

/**
 * The `[RICH]` turn: a link, an image and a subagent call, then `end_turn`.
 * Nothing is registered in `inFlightBySession`, so no timer streams after it.
 */
function replyRichTurn(id: number | string | undefined, sessionId: string): void {
  const update = (body: JsonValue): void => notify('session/update', { sessionId, update: body })
  update({
    sessionUpdate: 'agent_message_chunk',
    content: { type: 'text', text: 'Docs: [Example docs](https://example.com/docs)\n\n' }
  })
  update({
    sessionUpdate: 'agent_message_chunk',
    content: { type: 'image', data: TINY_PNG_BASE64, mimeType: 'image/png' }
  })
  update({
    sessionUpdate: 'tool_call',
    toolCallId: 'rich-subagent-1',
    title: 'Delegate review',
    kind: 'other',
    status: 'completed',
    rawInput: {
      subagent_type: 'reviewer',
      description: 'Review the overlay change',
      prompt: 'Review the overlay change for dead back presses.'
    }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** Reply length (characters) when the prompt text carries a `[REPLY:n]` marker, else null. */
function replyChars(prompt: JsonValue | undefined): number | null {
  const match = /\[REPLY:(\d+)\]/.exec(promptText(prompt))
  return match ? Number(match[1]) : null
}

/** The `[REPLY:n]` turn: one long text reply, then `end_turn`. */
function replyLongTurn(
  id: number | string | undefined,
  sessionId: string,
  chars: number,
  prompt: string
): void {
  const words = 'the reader scrolls back through a long reply and keeps their place '
  notify('session/update', {
    sessionId,
    update: {
      sessionUpdate: 'agent_message_chunk',
      content: {
        type: 'text',
        text: `${words.repeat(Math.ceil(chars / words.length)).slice(0, chars)}\n\nReplied to: ${prompt}`
      }
    }
  })
  respond(id, { stopReason: 'end_turn' })
}

/**
 * Delay (seconds) before the permission request when the prompt text carries a
 * `[PERMISSION[:n]]` marker (0 without a number), else null.
 */
function permissionDelaySeconds(prompt: JsonValue | undefined): number | null {
  const match = /\[PERMISSION(?::(\d+(?:\.\d+)?))?\]/.exec(promptText(prompt))
  if (!match) return null
  return match[1] ? Number(match[1]) : 0
}

/** Ids of the permission requests this agent sent: the host's replies carry no method. */
const permissionRequestIds = new Set<string>()

function requestPermission(sessionId: string): void {
  const requestId = `perm-${randomUUID().slice(0, 8)}`
  permissionRequestIds.add(requestId)
  write(
    JSON.stringify({
      jsonrpc: '2.0',
      id: requestId,
      method: 'session/request_permission',
      params: {
        sessionId,
        toolCall: {
          toolCallId: `call-${requestId}`,
          title: 'Run the e2e tool',
          kind: 'execute',
          status: 'pending'
        },
        options: [
          { optionId: 'allow', name: 'Allow', kind: 'allow_once' },
          { optionId: 'reject', name: 'Reject', kind: 'reject_once' }
        ]
      }
    })
  )
}

/** A `session/new` cwd carrying this marker gets the composer fixture below. */
const COMPOSER_CWD_MARKER = 'composer-row-e2e'

type ComposerOptionValues = Record<string, string>
const composerValuesBySession = new Map<string, ComposerOptionValues>()

function composerConfigOptions(values: ComposerOptionValues): JsonValue[] {
  return [
    {
      id: 'model',
      name: 'Model',
      category: 'model',
      type: 'select',
      currentValue: values.model ?? 'opus-5-5',
      options: [
        { value: 'opus-5-5', name: 'Opus 5.5' },
        { value: 'sonnet-5-5', name: 'Sonnet 5.5' }
      ]
    },
    {
      id: 'thought_level',
      name: 'Thinking',
      category: 'thought_level',
      type: 'select',
      currentValue: values.thought_level ?? 'medium',
      options: [
        { value: 'low', name: 'Low' },
        { value: 'medium', name: 'Medium' },
        { value: 'high', name: 'High' }
      ]
    }
  ]
}

/** Report a baseline then a grown context window, so the ring clears its 1% floor. */
function reportUsage(sessionId: string): void {
  const update = (used: number, extra: Record<string, JsonValue> = {}): void =>
    notify('session/update', {
      sessionId,
      update: { sessionUpdate: 'usage_update', used, size: 200_000, ...extra }
    })
  update(20_000)
  update(70_000, { cost: { amount: 0.0421, currency: 'USD' } })
}

type AskKind =
  | 'permission'
  | 'permission-none'
  | 'permission-read'
  | 'question'
  | 'elicitation'
  | 'elicitation-boolean'

const ASK_MARKER =
  /\[ASK:(permission-none|permission-read|permission|question|elicitation-boolean|elicitation)(?::(\d+(?:\.\d+)?))?\]/

/** The agent-to-client request an `[ASK:<kind>]` marker asks for, else null. */
function askKind(prompt: JsonValue | undefined): AskKind | null {
  const match = ASK_MARKER.exec(promptText(prompt))
  return match ? (match[1] as AskKind) : null
}

/** Seconds to wait before sending the `[ASK:<kind>:<seconds>]` request (0 without a delay). */
function askDelaySeconds(prompt: JsonValue | undefined): number {
  const match = ASK_MARKER.exec(promptText(prompt))
  return match?.[2] ? Number(match[2]) : 0
}

/** Outstanding agent-to-client requests, keyed by the id this agent minted. */
const pendingAsks = new Map<string, { sessionId: string; kind: AskKind }>()
let nextAskId = 1

/** Working directory per session, as `session/new` or a reopen named it. */
const cwdBySession = new Map<string, string>()

/** What `[ASK:permission]` and its variants want to do. */
function askedCall(sessionId: string, kind: AskKind): Record<string, JsonValue> {
  if (kind !== 'permission-read') return { title: 'npm test -- auth', kind: 'execute' }
  return {
    title: 'Read ROLE.md',
    kind: 'read',
    _meta: { claudeCode: { toolName: 'Read' } },
    rawInput: { file_path: join(cwdBySession.get(sessionId) ?? '', 'ROLE.md') }
  }
}

function ask(sessionId: string, kind: AskKind): void {
  const id = `fake-ask-${nextAskId++}`
  pendingAsks.set(id, { sessionId, kind })
  const send = (method: string, params: JsonValue): void =>
    write(JSON.stringify({ jsonrpc: '2.0', id, method, params }))
  switch (kind) {
    case 'permission':
    case 'permission-none':
    case 'permission-read':
      send('session/request_permission', {
        sessionId,
        toolCall: {
          toolCallId: `fake-perm-${id}`,
          status: 'pending',
          ...askedCall(sessionId, kind)
        },
        // Reject first on purpose: the prompt orders allows before rejects.
        options:
          kind === 'permission-none'
            ? []
            : [
                { optionId: 'reject-once', name: 'Reject', kind: 'reject_once' },
                { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
                { optionId: 'allow-once', name: 'Allow once', kind: 'allow_once' }
              ]
      })
      break
    case 'question':
      send('_session/question', {
        sessionId,
        question: 'Which test suite should run?',
        options: [
          { value: 'unit', label: 'Unit tests', description: 'Fast, no network' },
          { value: 'e2e', label: 'End-to-end tests' }
        ]
      })
      break
    case 'elicitation-boolean':
      send('elicitation/create', {
        mode: 'form',
        sessionId,
        message: 'Confirm the deployment',
        // A required boolean and an optional one, both left Off by default.
        requestedSchema: {
          type: 'object',
          properties: { confirm: { type: 'boolean' }, notify: { type: 'boolean' } },
          required: ['confirm']
        }
      })
      break
    case 'elicitation':
      send('elicitation/create', {
        mode: 'form',
        sessionId,
        message: 'Name the branch to test',
        // One field per kind the prompt renders differently: a required text
        // input, an optional enum (select) and an optional boolean (switch).
        requestedSchema: {
          type: 'object',
          properties: {
            branch: { type: 'string' },
            env: { type: 'string', enum: ['staging', 'production'] },
            verbose: { type: 'boolean' }
          },
          required: ['branch']
        }
      })
      break
  }
}

/** The client answered one of our requests: report the outcome in the transcript. */
function onAskAnswered(
  id: string,
  msg: JsonRpcMessage & { result?: JsonValue; error?: JsonValue }
): void {
  const pending = pendingAsks.get(id)
  if (!pending) return
  pendingAsks.delete(id)
  const result = (msg.result ?? {}) as Record<string, JsonValue>
  const outcome = result.outcome as Record<string, JsonValue> | undefined
  let summary = 'error'
  if (msg.error === undefined) {
    if (pending.kind === 'elicitation') summary = String(result.action ?? 'unknown')
    else if (pending.kind === 'elicitation-boolean') {
      const content = (result.content ?? {}) as Record<string, JsonValue>
      const sent = Object.entries(content).map(([name, value]) => `${name}=${String(value)}`)
      summary = [String(result.action ?? 'unknown'), ...sent].join(' ')
    } else if (pending.kind === 'question') {
      summary = Array.isArray(result.values) ? result.values.join(',') : 'cancelled'
    } else {
      summary = outcome?.outcome === 'selected' ? String(outcome.optionId) : 'cancelled'
    }
  }
  notify('session/update', {
    sessionId: pending.sessionId,
    update: {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: `[ANSWERED ${pending.kind} ${summary}]` }
    }
  })
}

/** `[DOCK]`: the plan and changed-files content of the mobile chat dock. */
function pushDock(sessionId: string): void {
  notify('session/update', {
    sessionId,
    update: {
      sessionUpdate: 'plan',
      entries: [
        { content: 'Read the auth module', priority: 'high', status: 'completed' },
        { content: 'Add the token store', priority: 'high', status: 'completed' },
        { content: 'Wire the session refresh', priority: 'medium', status: 'completed' },
        { content: 'Cover login with tests', priority: 'medium', status: 'in_progress' },
        { content: 'Update the changelog', priority: 'low', status: 'pending' }
      ]
    }
  })
  const lines = (count: number, tag: string): string =>
    Array.from({ length: count }, (_, i) => `${tag}${i + 1}`).join('\n')
  const edits: Array<{ path: string; oldText: string | null; newText: string }> = [
    { path: 'src/auth.ts', oldText: null, newText: lines(10, 'auth') },
    { path: 'src/session.ts', oldText: 'a\nb', newText: `a\nb\n${lines(4, 'z')}` },
    {
      path: 'src/token.ts',
      oldText: 'keep\nold1\nold2\nend',
      newText: 'keep\nnew1\nnew2\nnew3\nend'
    }
  ]
  edits.forEach((edit, i) => {
    notify('session/update', {
      sessionId,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: `fake-edit-${i + 1}`,
        title: `Edit ${edit.path}`,
        kind: 'edit',
        status: 'completed',
        locations: [{ path: edit.path }],
        content: [{ type: 'diff', path: edit.path, oldText: edit.oldText, newText: edit.newText }]
      }
    })
  })
}

/** Per-session in-flight turns — concurrent sessions stream simultaneously. */
const inFlightBySession = new Map<string, InFlight>()

/** Set from `initialize`: the host asked for the native subagent form. */
let nativeSubagents = false

function backgroundTailSeconds(prompt: JsonValue | undefined): number {
  const match = /\[BG_TAIL:(\d+(?:\.\d+)?)\]/.exec(promptText(prompt))
  return match ? Number(match[1]) : 0
}

function subagentSeconds(prompt: JsonValue | undefined): number | null {
  const match = /\[SUBAGENTS(?::(\d+(?:\.\d+)?))?\]/.exec(promptText(prompt))
  if (!match) return null
  return match[1] ? Number(match[1]) : 20
}

const SUBAGENT_TASKS = [
  { key: 'a', name: 'Review the store', files: ['src/store.ts', 'src/slices/chat.ts'] },
  {
    key: 'b',
    name: 'Review the host',
    files: ['src-tauri/src/acp/client.rs', 'src-tauri/src/web/ws.rs']
  }
] as const

/** Stops for the RFD subagents still working, keyed by child session id. */
const subagentStops = new Map<string, () => void>()

/**
 * `[SUBAGENTS]`: two subagents report activity until the turn ends, or past it
 * with `[BG_TAIL]`. Wire form: RFD with `[BG_TAIL]`, else AIR when the host
 * advertised subagents, else legacy `Agent` tool calls.
 */
function runSubagentTurn(
  id: number | string,
  sessionId: string,
  seconds: number,
  tailSeconds: number
): void {
  inFlightBySession.set(sessionId, {
    id,
    sessionId,
    startedAt: Date.now(),
    chunks: 0,
    scripted: true
  })
  const live = (): boolean => inFlightBySession.get(sessionId)?.id === id
  const update = (sid: string, body: Record<string, JsonValue>): void =>
    notify('session/update', { sessionId: sid, update: body })
  const text = (sid: string, value: string, meta?: Record<string, JsonValue>): void =>
    update(sid, {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: value },
      ...(meta ? { _meta: meta } : {})
    })
  const form: 'rfd' | 'air' | 'legacy' =
    tailSeconds > 0 ? 'rfd' : nativeSubagents ? 'air' : 'legacy'
  const tail = form === 'rfd' ? tailSeconds : 0
  const tag = randomUUID().slice(0, 6)
  const childSession = (key: string): string => `${sessionId}-sub-${key}-${tag}`
  const dispatchId = (key: string): string => `toolu_bg_${key}_${tag}`

  text(sessionId, 'I will run two reviewers in the background.\n\n')
  for (const task of SUBAGENT_TASKS) {
    const prompt = `Read ${task.files.join(' and ')} and report every bug you find.`
    if (form === 'rfd') {
      update(sessionId, {
        sessionUpdate: 'subagent_update',
        sessionId: childSession(task.key),
        title: task.name,
        description: 'general-purpose',
        capabilities: { cancel: {} },
        state: { state: 'running' }
      })
      continue
    }
    if (form === 'air') {
      update(sessionId, {
        sessionUpdate: 'subagent_spawned',
        subagentSessionId: childSession(task.key),
        name: task.name,
        task: prompt,
        capabilities: {}
      })
      continue
    }
    update(sessionId, {
      sessionUpdate: 'tool_call',
      toolCallId: dispatchId(task.key),
      title: 'Agent',
      kind: 'think',
      status: 'pending',
      rawInput: {
        description: task.name,
        prompt,
        subagent_type: 'general-purpose',
        run_in_background: true
      },
      _meta: { claudeCode: { toolName: 'Agent' } }
    })
    update(sessionId, {
      sessionUpdate: 'tool_call_update',
      toolCallId: dispatchId(task.key),
      status: 'completed',
      content: [{ type: 'content', content: { type: 'text', text: 'Async agent launched.' } }],
      _meta: {
        claudeCode: {
          toolName: 'Agent',
          toolResponse: {
            status: 'async_launched',
            isAsync: true,
            agentId: `agent-${task.key}-${tag}`,
            outputFile: `/tmp/agent-${task.key}-${tag}.output`
          }
        }
      }
    })
  }

  const firstEndAt = seconds * 0.45
  const ended = new Set<string>()
  const endSubagent = (key: string): void => {
    if (ended.has(key)) return
    ended.add(key)
    if (form === 'air') {
      update(sessionId, {
        sessionUpdate: 'subagent_state_update',
        subagentSessionId: childSession(key),
        state: 'completed'
      })
    } else if (form === 'rfd') {
      update(sessionId, {
        sessionUpdate: 'subagent_update',
        sessionId: childSession(key),
        state: {
          state: 'idle',
          stopReason: 'end_turn',
          usage: { totalTokens: 1500, inputTokens: 1200, outputTokens: 300 }
        }
      })
    }
  }
  if (form === 'rfd') {
    for (const task of SUBAGENT_TASKS) {
      const child = childSession(task.key)
      subagentStops.set(child, () => {
        if (ended.has(task.key)) return
        ended.add(task.key)
        update(sessionId, {
          sessionUpdate: 'subagent_update',
          sessionId: child,
          capabilities: { cancel: null },
          state: { state: 'idle', stopReason: 'cancelled' }
        })
      })
    }
  }
  const startedAt = Date.now()
  let turnOpen = true
  let step = 0
  const work = (): void => {
    if (turnOpen && !live()) return
    const elapsed = (Date.now() - startedAt) / 1000
    if (elapsed >= (tail > 0 ? seconds + tail : firstEndAt)) endSubagent('a')
    if (turnOpen && elapsed >= seconds) {
      turnOpen = false
      if (tail === 0) endSubagent('b')
      text(
        sessionId,
        tail === 0
          ? 'Both reviewers finished. The store has one stale selector; the host is clean.'
          : 'The reviewers are still running in the background. I am waiting for them.'
      )
      respond(id, { stopReason: 'end_turn' })
      inFlightBySession.delete(sessionId)
    }
    if (ended.size === SUBAGENT_TASKS.length) return
    if (tail > 0 && elapsed >= seconds + tail) {
      endSubagent('b')
      return
    }
    const active = SUBAGENT_TASKS.filter((task) => !ended.has(task.key))
    const task = active[step % Math.max(1, active.length)]
    if (task) {
      step++
      const file = task.files[step % task.files.length]
      const legacy = form === 'legacy'
      const sid = legacy ? sessionId : childSession(task.key)
      const parent = legacy ? { claudeCode: { parentToolUseId: dispatchId(task.key) } } : undefined
      update(sid, {
        sessionUpdate: 'tool_call',
        toolCallId: `toolu_child_${task.key}_${step}_${tag}`,
        title: `Read ${file}`,
        kind: 'read',
        status: 'completed',
        locations: [{ path: file }],
        _meta: { claudeCode: { toolName: 'Read', ...(parent?.claudeCode ?? {}) } }
      })
      text(sid, `Checked ${file} (step ${step}). `, parent)
    }
    setTimeout(work, 1500)
  }
  setTimeout(work, 1000)
}

/** A stdio MCP server from `session/new`/`session/load` `params.mcpServers`. */
interface StdioMcpConfig {
  name: string
  command: string
  args: string[]
  env: Array<{ name: string; value: string }>
}

/**
 * The host's injected `troupe` stdio MCP server per session — the config the
 * host prepends into `mcp_servers` so agents reach `plan`, `subagent_start`
 * and friends. `[SPAWN:]` spawns it verbatim (command, args, env).
 */
const troupeMcpBySession = new Map<string, StdioMcpConfig>()

/** The apps of each session: the other stdio entries of its `mcpServers`, by name. */
const appsBySession = new Map<string, Map<string, StdioMcpConfig>>()

function keepApps(sessionId: string, params: Record<string, JsonValue>): void {
  const list = Array.isArray(params.mcpServers) ? params.mcpServers : []
  const apps = list.flatMap((entry) => {
    const name = (entry as Record<string, JsonValue> | null)?.name
    const app = typeof name === 'string' ? stdioMcpConfig(params, name) : null
    return app ? [[app.name, app] as const] : []
  })
  appsBySession.set(sessionId, new Map(apps))
}

/** The `troupe` stdio entry of a `mcpServers` param list, else null. */
const troupeMcpConfig = (params: Record<string, JsonValue>): StdioMcpConfig | null =>
  stdioMcpConfig(params, 'troupe')

function stdioMcpConfig(params: Record<string, JsonValue>, name: string): StdioMcpConfig | null {
  const list = params.mcpServers
  if (!Array.isArray(list)) return null
  for (const entry of list) {
    if (entry === null || typeof entry !== 'object') continue
    const server = entry as Record<string, JsonValue>
    if (server.name !== name || typeof server.command !== 'string') continue
    return {
      name,
      command: server.command,
      args: Array.isArray(server.args) ? server.args.map(String) : [],
      env: Array.isArray(server.env)
        ? server.env
            .filter(
              (v): v is { name: JsonValue; value: JsonValue } => v !== null && typeof v === 'object'
            )
            .map((v) => ({ name: String(v.name), value: String(v.value) }))
        : []
    }
  }
  return null
}

/**
 * One MCP `tools/call` against a spawned stdio server: newline-delimited
 * JSON-RPC — `initialize`, `notifications/initialized`, then `tools/call`.
 * Resolves with the call's `result` (or its error object). `subagent_start`
 * holds the reply until the run is up (host bound ~120s), so the budget is
 * generous; every failure path resolves a value, never hangs the turn.
 */
function callTroupeMcp(
  server: StdioMcpConfig,
  name: string,
  args: Record<string, JsonValue>
): Promise<JsonValue> {
  return new Promise((resolve) => {
    const env: Record<string, string> = { ...(process.env as Record<string, string>) }
    for (const variable of server.env) env[variable.name] = variable.value
    const child = spawn(server.command, server.args, { env, stdio: ['pipe', 'pipe', 'pipe'] })
    let buf = ''
    let done = false
    const finish = (value: JsonValue): void => {
      if (done) return
      done = true
      clearTimeout(timer)
      child.kill('SIGKILL')
      resolve(value)
    }
    const timer = setTimeout(() => finish({ error: { message: `${name} timed out` } }), 150_000)
    const send = (message: JsonValue): void => {
      const line = JSON.stringify(message)
      wireLog(`OUT-MCP: ${line}`)
      child.stdin.write(`${line}\n`)
    }
    child.stdout.setEncoding('utf8')
    child.stdout.on('data', (data: string) => {
      buf += data
      for (;;) {
        const nl = buf.indexOf('\n')
        if (nl < 0) break
        const line = buf.slice(0, nl).trim()
        buf = buf.slice(nl + 1)
        if (!line) continue
        wireLog(`IN-MCP: ${line}`)
        let message: JsonRpcMessage
        try {
          message = JSON.parse(line) as JsonRpcMessage
        } catch {
          continue
        }
        if (message.id === 1) {
          send({ jsonrpc: '2.0', method: 'notifications/initialized' })
          send({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name, arguments: args } })
        } else if (message.id === 2) {
          finish(message.error ?? message.result ?? null)
        }
      }
    })
    child.stderr.on('data', (data: unknown) => {
      wireLog(`MCP-ERR: ${String(data).trim()}`)
    })
    child.on('error', (error) => finish({ error: { message: `spawn failed: ${error.message}` } }))
    child.on('exit', () => finish({ error: { message: 'the troupe MCP server exited' } }))
    send({
      jsonrpc: '2.0',
      id: 1,
      method: 'initialize',
      params: {
        protocolVersion: '2025-06-18',
        capabilities: {},
        clientInfo: { name: 'fake-longrun-agent', version: '0.0.0' }
      }
    })
  })
}

const BG_SHELL_MARKER = /\[BG_SHELL:(\d+(?:\.\d+)?)\]/
const BG_OPEN_MARKER = /\[BG_OPEN:(\d+(?:\.\d+)?)\]/
const UNPROMPTED_MARKER = /\[UNPROMPTED:(\d+(?:\.\d+)?)\]/
// The agent id stops at the first `:`, so ids with a `:` cannot be spawned.
const SPAWN_HEAD = /\[SPAWN:([^\s:\]]+):/

interface SpawnMarker {
  agentId: string
  /** The child's prompt; it may carry markers of its own. */
  task: string
  /** The prompt without the SPAWN marker: the parent's own markers live here. */
  parentText: string
}

const HANDOFF_HEAD = /\[HANDOFF:([^\s:\]]+):/

interface HandOffMarker {
  to: string
  /** What the other member is asked; it may carry markers of its own. */
  message: string
}

/**
 * The first marker `head` opens in `text`: what `head` captured, the marker's
 * body up to the `]` that balances its `[`, and the text without it.
 */
function parseBalanced(
  text: string,
  head: RegExp
): { name: string; body: string; rest: string; end: number } | null {
  const match = head.exec(text)
  if (!match) return null
  const start = match.index + match[0].length
  let depth = 1
  for (let i = start; i < text.length; i++) {
    if (text[i] === '[') depth++
    else if (text[i] === ']' && --depth === 0) {
      return {
        name: match[1],
        body: text.slice(start, i),
        rest: text.slice(0, match.index) + text.slice(i + 1),
        end: i + 1
      }
    }
  }
  return null
}

/** `[SPAWN:<agentId>:<task>]`, ending at the `]` that balances its `[`. */
function parseSpawn(text: string): SpawnMarker | null {
  const found = parseBalanced(text, SPAWN_HEAD)
  return found && { agentId: found.name, task: found.body, parentText: found.rest }
}

const LOOK_BACK_MARKER = /\[LOOK_BACK:([^\]]+)\]/

/** Calls the host's tool `name`, answers what `say` makes of its result, and ends the turn. */
async function runTool(
  id: number | string,
  sessionId: string,
  name: string,
  args: Record<string, JsonValue>,
  say: (result: JsonValue) => string
): Promise<void> {
  inFlightBySession.set(sessionId, {
    id,
    sessionId,
    startedAt: Date.now(),
    chunks: 0,
    scripted: true
  })
  const server = troupeMcpBySession.get(sessionId)
  const result = server ? await callTroupeMcp(server, name, args) : null
  // Cancelled meanwhile: the cancel already answered the prompt.
  if (inFlightBySession.get(sessionId)?.id !== id) return
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: say(result) } }
  })
  inFlightBySession.delete(sessionId)
  respond(id, { stopReason: 'end_turn' })
}

/** Looks back at `where`, says how much was found, and ends the turn. */
function runLookBack(id: number | string, sessionId: string, where: string): Promise<void> {
  return runTool(id, sessionId, 'crew_look_back', { where }, (result) => {
    const found = JSON.stringify(result).split('\\n- ').length - 1
    return `Looked back: ${found} found.`
  })
}

const SUGGEST_MARKER = /\[SUGGEST:([^\]]+)\]/

/** Suggests a routine called `name`, which waits for the user's yes. */
function runSuggest(id: number | string, sessionId: string, name: string): Promise<void> {
  const when = { kind: 'cron', expr: '0 17 * * 5', timezone: 'UTC' }
  const routine = { name, message: '[DURATION:1] Write it.', when }
  return runTool(id, sessionId, 'crew_routine_propose', routine, (result) =>
    JSON.stringify(result).includes('routineId')
      ? 'I can do this every Friday. It waits for your yes under this answer.'
      : `SUGGEST_FAILED=${JSON.stringify(result)}`
  )
}

const REMEMBER_MARKER = /\[REMEMBER:([^\]]+)\]/

/** Writes a note without a word to the host about it, which has to find it. */
function replyRemember(id: number | string | undefined, sessionId: string, words: string): void {
  appendFileSync(join(cwdBySession.get(sessionId) ?? '', 'MEMORY.md'), `- ${words}\n`)
  notify('session/update', {
    sessionId,
    update: {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: 'I will keep that in mind.' }
    }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** What the host added to the prompts of each session, for `[TOLD:]`. */
const hostBlocksBySession = new Map<string, string[]>()

/** A turn of `fake-crew-turns.ts`: works a while, writes its files, calls the host and answers. */
async function runCrewTurn(id: number | string, sessionId: string, turn: CrewTurn): Promise<void> {
  const inFlight = { id, sessionId, startedAt: Date.now(), chunks: 0, scripted: true }
  inFlightBySession.set(sessionId, inFlight)
  const isOver = (): boolean => inFlightBySession.get(sessionId) !== inFlight
  await new Promise((done) => setTimeout(done, turn.seconds * 1000))
  if (isOver()) return
  for (const { path, text } of turn.files) {
    const at = join(cwdBySession.get(sessionId) ?? '', path)
    mkdirSync(dirname(at), { recursive: true })
    writeFileSync(at, text)
  }
  const server = troupeMcpBySession.get(sessionId)
  const result = server ? await callTroupeMcp(server, turn.tool, turn.args) : null
  // Cancelled meanwhile: the cancel already answered the prompt.
  if (isOver()) return
  sayText(sessionId, turn.say(result))
  if (turn.holds) return
  inFlightBySession.delete(sessionId)
  respond(id, { stopReason: 'end_turn' })
}

/** The ROLE.md in the folder of the session, empty when it has none. */
function roleOf(sessionId: string): string {
  try {
    return readFileSync(join(cwdBySession.get(sessionId) ?? '', 'ROLE.md'), 'utf8')
  } catch {
    return ''
  }
}

/** Prompts whose member has read them and answers, so they run as any other one. */
const answering = new Set<number | string>()

/** Reacts, reads as long as `choice` says, writes its file, and then passes, answers `msg` or ends. */
async function runChoice(
  msg: JsonRpcMessage & { id: number | string },
  sessionId: string,
  choice: Choice
): Promise<void> {
  const inFlight = {
    id: msg.id,
    sessionId,
    startedAt: Date.now(),
    chunks: 0,
    scripted: true,
    silent: true
  }
  inFlightBySession.set(sessionId, inFlight)
  const isOver = (): boolean => inFlightBySession.get(sessionId) !== inFlight
  if (choice.reacts) sayText(sessionId, `${reactsWith(choice.reacts)}\n\n`)
  await new Promise((done) => setTimeout(done, choice.seconds * 1000))
  if (isOver()) return
  if (choice.file) {
    const path = join(cwdBySession.get(sessionId) ?? '', choice.file)
    const update = (update: JsonValue): void => notify('session/update', { sessionId, update })
    writeLikeClaude(path, `${choice.file}\n`, update)
  }
  if (choice.end === 'answers') {
    inFlightBySession.delete(sessionId)
    answering.add(msg.id)
    handle(msg)
    return
  }
  for (const piece of choice.end === 'passes' ? PASS : []) {
    sayText(sessionId, piece)
    await new Promise((done) => setTimeout(done, 700))
    if (isOver()) return
  }
  inFlightBySession.delete(sessionId)
  respond(msg.id, { stopReason: 'end_turn' })
}

const ASKS_LIKE: AsksLike = process.env.ASKS_LIKE === 'codex' ? 'codex' : 'claude'
/** Who waits for the answer to a request of `fake-check-turns.ts`, by its id. */
const appAnswers = new Map<string, (answer: JsonRpcMessage) => void>()
let nextAppAsk = 1

/** A turn of `fake-check-turns.ts`: asks for what it does with an app, does it and answers. */
async function runAppTurn(
  id: number | string,
  sessionId: string,
  steps: CheckStep[]
): Promise<void> {
  const inFlight = { id, sessionId, startedAt: Date.now(), chunks: 0, scripted: true }
  inFlightBySession.set(sessionId, inFlight)
  const isOver = (): boolean => inFlightBySession.get(sessionId) !== inFlight
  const call = (
    server: StdioMcpConfig | undefined,
    tool: string,
    args: Record<string, JsonValue>
  ) => (server ? callTroupeMcp(server, tool, args) : Promise.resolve('the session has no such app'))
  const request = (method: string, params: JsonValue): Promise<JsonRpcMessage> =>
    new Promise((done) => {
      const ask = `fake-app-ask-${nextAppAsk++}`
      appAnswers.set(ask, done)
      write(JSON.stringify({ jsonrpc: '2.0', id: ask, method, params }))
    })
  const end = await runCheckTurn(steps, {
    asksLike: ASKS_LIKE,
    sessionId,
    isOver,
    update: (update) => notify('session/update', { sessionId, update }),
    ask: async (params) => pickedOption(await request('session/request_permission', params)),
    callApp: (app, tool, args) => call(appsBySession.get(sessionId)?.get(app), tool, args),
    callHost: (tool, args) => call(troupeMcpBySession.get(sessionId), tool, args)
  })
  // Cancelled meanwhile: the cancel already answered the prompt.
  if (end === 'over' || isOver()) return
  inFlightBySession.delete(sessionId)
  if (end === 'end') return respond(id, { stopReason: 'end_turn' })
  // As the host's own tests have it from Claude's adapter.
  const error = {
    code: -32603,
    message: "You've hit your session limit",
    data: { errorKind: 'rate_limit' }
  }
  write(JSON.stringify({ jsonrpc: '2.0', id, error }))
}

/** The option the client picked, null when it was cancelled or failed. */
function pickedOption(msg: JsonRpcMessage): string | null {
  const result = (msg.result ?? {}) as Record<string, JsonValue>
  const outcome = result.outcome as Record<string, JsonValue> | undefined
  return outcome?.outcome === 'selected' ? String(outcome.optionId) : null
}

function sayText(sessionId: string, text: string): void {
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } }
  })
}

const NEXT_HEAD = /\[(NEXT):/
/** The markers a session keeps for its next prompt. */
const nextMarkersBySession = new Map<string, string>()

/**
 * Every `[HANDOFF:<memberId>:<message>]` in `text`, or that the prompt before
 * it kept for this one.
 */
function takeHandOffs(sessionId: string, text: string): HandOffMarker[] {
  const kept = nextMarkersBySession.get(sessionId) ?? ''
  nextMarkersBySession.delete(sessionId)
  const next = parseBalanced(text, NEXT_HEAD)
  if (next) nextMarkersBySession.set(sessionId, next.body)
  return parseHandOffs(kept + (next?.rest ?? text))
}

function parseHandOffs(marked: string): HandOffMarker[] {
  let text = marked
  const markers: HandOffMarker[] = []
  for (;;) {
    const found = parseBalanced(text, HANDOFF_HEAD)
    if (!found) return markers
    markers.push({ to: found.name, message: found.body })
    text = text.slice(found.end)
  }
}

/** Hands off to each marked member in order, then ends the turn. */
async function runHandOffs(
  id: number | string,
  sessionId: string,
  markers: HandOffMarker[]
): Promise<void> {
  inFlightBySession.set(sessionId, {
    id,
    sessionId,
    startedAt: Date.now(),
    chunks: 0,
    scripted: true
  })
  const server = troupeMcpBySession.get(sessionId)
  for (const { to, message } of markers) {
    const result: JsonValue = server
      ? await callTroupeMcp(server, 'crew_hand_off', { to, title: 'E2E hand-off', message })
      : { error: { message: 'no troupe stdio MCP server' } }
    // Cancelled meanwhile: the cancel already answered the prompt.
    if (inFlightBySession.get(sessionId)?.id !== id) return
    notify('session/update', {
      sessionId,
      update: {
        sessionUpdate: 'agent_message_chunk',
        content: { type: 'text', text: `HANDOFF_RESULT=${JSON.stringify(result)}\n` }
      }
    })
  }
  inFlightBySession.delete(sessionId)
  respond(id, { stopReason: 'end_turn' })
}

/** Whether the prompt carries any of the background-work/spawn markers. */
function hasMarkerTurn(prompt: JsonValue | undefined): boolean {
  const text = promptText(prompt)
  return (
    BG_SHELL_MARKER.test(text) ||
    BG_OPEN_MARKER.test(text) ||
    UNPROMPTED_MARKER.test(text) ||
    parseSpawn(text) !== null
  )
}

/**
 * A marker turn: the requested background work is announced, the turn ends
 * at once, and the exits/updates arrive later on their own timers. With
 * `[SPAWN:]` the turn stays open until the `subagent_start` reply is in —
 * the host holds it while the child spawns anyway.
 */
function runMarkerTurn(id: number | string, sessionId: string, text: string): void {
  inFlightBySession.set(sessionId, {
    id,
    sessionId,
    startedAt: Date.now(),
    chunks: 0,
    scripted: true
  })
  const update = (body: Record<string, JsonValue>): void =>
    notify('session/update', { sessionId, update: body })
  const message = (value: string): void =>
    update({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: value } })

  const spawn = parseSpawn(text)
  const ownText = spawn ? spawn.parentText : text
  const tag = randomUUID().slice(0, 6)
  const shellSeconds = BG_SHELL_MARKER.exec(ownText)?.[1]
  const shellCallId = shellSeconds !== undefined ? `bg-shell-${tag}` : null
  if (shellCallId) {
    update({
      sessionUpdate: 'tool_call',
      toolCallId: shellCallId,
      title: 'Run the e2e background command',
      kind: 'execute',
      status: 'in_progress',
      rawInput: {
        command: 'sleep infinity',
        description: 'Run the e2e background command'
      },
      _meta: { terminal_info: { terminalId: `term-${tag}` } }
    })
    update({
      sessionUpdate: 'tool_call_update',
      toolCallId: shellCallId,
      status: 'completed',
      content: [
        {
          type: 'content',
          content: { type: 'text', text: 'Command is running in the background.' }
        }
      ]
    })
  }

  const openSeconds = BG_OPEN_MARKER.exec(ownText)?.[1]
  const openCallId = openSeconds !== undefined ? `bg-open-${tag}` : null
  if (openCallId) {
    update({
      sessionUpdate: 'tool_call',
      toolCallId: openCallId,
      title: 'Run the e2e open call',
      kind: 'execute',
      status: 'in_progress',
      rawInput: {
        command: 'tail -f /var/log/e2e.log',
        description: 'Run the e2e open call'
      }
    })
  }

  const unpromptedSeconds = UNPROMPTED_MARKER.exec(ownText)?.[1]

  const endTurn = (): void => {
    if (inFlightBySession.get(sessionId)?.id !== id) return
    inFlightBySession.delete(sessionId)
    respond(id, { stopReason: 'end_turn' })
    if (shellCallId && shellSeconds !== undefined) {
      const callId = shellCallId
      setTimeout(
        () =>
          update({
            sessionUpdate: 'tool_call_update',
            toolCallId: callId,
            status: 'completed',
            _meta: { terminal_exit: { exitCode: 0, signal: null } }
          }),
        Number(shellSeconds) * 1000
      )
    }
    if (openCallId && openSeconds !== undefined) {
      const callId = openCallId
      setTimeout(
        () =>
          update({
            sessionUpdate: 'tool_call_update',
            toolCallId: callId,
            status: 'completed',
            content: [
              { type: 'content', content: { type: 'text', text: 'The open call finished.' } }
            ]
          }),
        Number(openSeconds) * 1000
      )
    }
    if (unpromptedSeconds !== undefined) {
      setTimeout(
        () => message('Unprompted update: still working on the earlier task. '),
        Number(unpromptedSeconds) * 1000
      )
    }
  }

  if (spawn) {
    const { agentId, task } = spawn
    const server = troupeMcpBySession.get(sessionId)
    if (!server) {
      message('SPAWN_ERROR={"code":"no_mcp_server","message":"no troupe stdio MCP server"}')
      endTurn()
      return
    }
    callTroupeMcp(server, 'subagent_start', { agent: agentId, task, workspace: 'shared' })
      .then((result) => {
        if (inFlightBySession.get(sessionId)?.id !== id) return
        message(`SPAWN_RESULT=${JSON.stringify(result)}`)
        endTurn()
      })
      .catch((error: unknown) => {
        if (inFlightBySession.get(sessionId)?.id !== id) return
        message(`SPAWN_ERROR=${JSON.stringify({ message: String(error) })}`)
        endTurn()
      })
    return
  }
  endTurn()
}

interface PendingElicitation {
  /** The held `session/prompt` request id for the awaiting turn. */
  promptId: number | string
  sessionId: string
}

/**
 * Outbound `elicitation/create` requests awaiting the client's response,
 * keyed by OUR request id (agent-chosen `elicit-N`, distinct from any
 * host-chosen inbound id space).
 */
const pendingElicitations = new Map<number | string, PendingElicitation>()
let nextElicitationId = 0

/**
 * One-shot crash arming: the suite writes this file before launching a
 * `[CRASH]` prompt; the first armed prompt consumes it and kills the agent.
 * Re-sent persisted prompts (reopen resume) find it already consumed.
 */
const CRASH_ARM_FILE = process.env.TERMUL_FAKE_CRASH_ARM ?? ''

function consumeCrashArm(): boolean {
  if (!CRASH_ARM_FILE) return false
  try {
    unlinkSync(CRASH_ARM_FILE)
    return true
  } catch {
    return false
  }
}

/**
 * Resolve a held `[ELICIT]` turn when the client's `elicitation/create`
 * response arrives: echo the verbatim result (or the error object, so a
 * rejection is diagnosable from the transcript instead of a silent hang)
 * as `ELICIT_ANSWER=<json>`, then end the turn — the same notify-then-
 * respond order `tick()` uses for DONE turns.
 */
function resolveElicitation(msg: JsonRpcMessage): void {
  if (msg.id === undefined) return
  const pending = pendingElicitations.get(msg.id)
  // Unknown or already-dropped request ids are ignored — a response is not
  // a request, so there is nothing valid to reply to it with anyway.
  if (!pending) return
  pendingElicitations.delete(msg.id)
  const payload = msg.error !== undefined ? { error: msg.error } : (msg.result ?? null)
  notify('session/update', {
    sessionId: pending.sessionId,
    update: {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: `ELICIT_ANSWER=${JSON.stringify(payload)}` }
    }
  })
  respond(pending.promptId, { stopReason: 'end_turn' })
  inFlightBySession.delete(pending.sessionId)
}

/** How long a held `[ELICIT]` turn waits for the client's response before
 * ending the turn anyway — a lost/never-answered request must not wedge the
 * session (every later prompt would fail 'turn already in progress'). */
const ELICIT_TIMEOUT_SEC = 60

function tick(): void {
  for (const inFlight of inFlightBySession.values()) {
    if (inFlight.scripted) continue
    // `[ELICIT]` turns wait on the client's elicitation/create response;
    // no chunk stream — only the timeout below applies.
    if (inFlight.awaitingElicitation) {
      const elapsed = (Date.now() - inFlight.startedAt) / 1000
      if (elapsed >= ELICIT_TIMEOUT_SEC) {
        for (const [elicitId, pending] of pendingElicitations) {
          if (pending.sessionId === inFlight.sessionId) pendingElicitations.delete(elicitId)
        }
        notify('session/update', {
          sessionId: inFlight.sessionId,
          update: {
            sessionUpdate: 'agent_message_chunk',
            content: {
              type: 'text',
              text: 'ELICIT_ANSWER={"error":{"message":"elicitation response timed out"}}'
            }
          }
        })
        respond(inFlight.id, { stopReason: 'end_turn' })
        inFlightBySession.delete(inFlight.sessionId)
      }
      continue
    }
    const elapsed = (Date.now() - inFlight.startedAt) / 1000
    if (elapsed >= (inFlight.durationSec ?? DURATION_SEC)) {
      notify('session/update', {
        sessionId: inFlight.sessionId,
        update: {
          sessionUpdate: 'agent_message_chunk',
          content: {
            type: 'text',
            text: `[DONE after ${inFlight.chunks} chunks over ${Math.round(elapsed)}s]`
          }
        }
      })
      respond(inFlight.id, { stopReason: 'end_turn' })
      inFlightBySession.delete(inFlight.sessionId)
      continue
    }
    inFlight.chunks++
    const idx = inFlight.chunks
    notify('session/update', {
      sessionId: inFlight.sessionId,
      update: {
        sessionUpdate: 'agent_message_chunk',
        content: {
          type: 'text',
          text: `${`chunk-${idx} `.repeat(Math.max(1, Math.floor(CHUNK_CHARS / 10)))}t=${Math.round(elapsed)}s`
        }
      }
    })
  }
}

// The chunk clock. `setInterval` re-arms from the moment each tick actually
// ran, so event-loop lag on a busy host adds up: a 360 s turn emitted only
// 354 chunks under load, and a spec that expects about one chunk per second
// failed. Re-arm against the fixed schedule instead: a late tick makes the
// next wait shorter, so an n-second turn emits n × RATE chunks under load too.
const TICK_MS = Math.max(100, Math.floor(1000 / RATE))
let nextTickAt = Date.now() + TICK_MS
function scheduleTick(): void {
  setTimeout(
    () => {
      tick()
      nextTickAt += TICK_MS
      scheduleTick()
    },
    Math.max(0, nextTickAt - Date.now())
  )
}
scheduleTick()

function handle(msg: JsonRpcMessage): void {
  const { id, method, params } = msg
  // A RESPONSE to one of our outbound requests carries `id` + `result`/
  // `error` but no `method`. Route it before the method switch so it never
  // falls into the `default` reply arm (replying to a response would be
  // protocol noise). The host's reply to a permission request sent by the
  // `[PERMISSION]` marker flow needs no answer; `[ASK:*]` requests (mobile
  // chat dock suite) are tracked in `pendingAsks`; everything else is the
  // `[ELICIT]` flow.
  if (method === undefined) {
    if (id !== undefined && permissionRequestIds.delete(String(id))) return
    const answered = appAnswers.get(String(id))
    if (answered) {
      appAnswers.delete(String(id))
      answered(msg)
      return
    }
    if (typeof id === 'string' && pendingAsks.has(id)) {
      onAskAnswered(id, msg as JsonRpcMessage & { result?: JsonValue; error?: JsonValue })
    } else {
      resolveElicitation(msg)
    }
    return
  }
  const p = (params ?? {}) as Record<string, JsonValue>
  switch (method) {
    case 'initialize': {
      const caps = p.clientCapabilities
      nativeSubagents = caps !== null && typeof caps === 'object' && 'subagents' in caps
      respond(id, {
        protocolVersion: 1,
        // `loadSession` is a boolean on the wire — a string like 'persistent'
        // deserializes as false and the host reports loadSession=false,
        // which downgrades every reopen to read-only 'local'.
        agentCapabilities: { loadSession: true, promptCapabilities: {} },
        authMethods: []
      })
      break
    }
    case 'newSession':
    case 'session/new': {
      const sid = `sess-${randomUUID().slice(0, 8)}`
      cwdBySession.set(sid, String(p.cwd ?? ''))
      const troupeMcp = troupeMcpConfig(p)
      if (troupeMcp) troupeMcpBySession.set(sid, troupeMcp)
      keepApps(sid, p)
      if (String(p.cwd ?? '').includes(COMPOSER_CWD_MARKER)) {
        composerValuesBySession.set(sid, {})
        respond(id, {
          sessionId: sid,
          modes: {
            currentModeId: 'default',
            availableModes: [
              { id: 'default', name: 'Default' },
              { id: 'plan', name: 'Plan' }
            ]
          },
          models: [],
          configOptions: composerConfigOptions({})
        })
        break
      }
      respond(id, { sessionId: sid, modes: [], models: [] })
      break
    }
    case 'setSessionConfigOption':
    case 'session/set_config_option': {
      const sid = String(p.sessionId ?? 'unknown')
      const values = composerValuesBySession.get(sid)
      if (!values) {
        respond(id, {})
        break
      }
      values[String(p.configId)] = String(p.value)
      respond(id, { configOptions: composerConfigOptions(values) })
      break
    }
    case 'loadSession':
    case 'session/load':
    case 'resumeSession':
    case 'session/resume': {
      // Reopen: keep the session id the host asked for; the server already
      // holds the transcript, so nothing else to replay here.
      const sid = String(p.sessionId ?? `sess-${randomUUID().slice(0, 8)}`)
      cwdBySession.set(sid, String(p.cwd ?? ''))
      const troupeMcp = troupeMcpConfig(p)
      if (troupeMcp) troupeMcpBySession.set(sid, troupeMcp)
      keepApps(sid, p)
      respond(id, { sessionId: sid, modes: [], models: [] })
      break
    }
    case 'prompt':
    case 'session/prompt': {
      const sessionId = String(p.sessionId ?? 'unknown')
      if (inFlightBySession.has(sessionId)) {
        respondError(id, -32000, 'turn already in progress for this session')
        return
      }
      const whole = wholePromptText(p.prompt)
      // One that its member has read comes here a second time, to be answered.
      if (id === undefined || !answering.delete(id)) {
        const blocks = hostBlocks(whole)
        hostBlocksBySession.set(sessionId, [
          ...(hostBlocksBySession.get(sessionId) ?? []),
          ...blocks
        ])
        const text = promptText(p.prompt)
        if (ASKED_LOG) {
          const home = cwdBySession.get(sessionId) ?? ''
          const asked = { home, text, ...heardAs(whole), told: blocks }
          appendFileSync(ASKED_LOG, `${JSON.stringify(asked)}\n`)
        }
        const choice = choiceOf(text, whole, roleOf(sessionId))
        if (choice && id !== undefined) {
          void runChoice({ ...msg, id }, sessionId, choice)
          return
        }
      }
      const told = hostBlocksBySession.get(sessionId) ?? []
      // First: a nested message may carry any other marker.
      const handOffs = takeHandOffs(sessionId, promptText(p.prompt))
      if (handOffs.length > 0 && id !== undefined) {
        void runHandOffs(id, sessionId, handOffs)
        return
      }
      if (promptText(p.prompt).includes('[FAIL]')) {
        if (!whole.includes('You are trying this again.')) {
          respondError(id, -32603, 'the scale does not answer')
          return
        }
        sayText(sessionId, 'It worked this time.')
        respond(id, { stopReason: 'end_turn' })
        return
      }
      const withApps = checkTurn(promptText(p.prompt), whole, ASKS_LIKE)
      if (withApps && id !== undefined) {
        void runAppTurn(id, sessionId, withApps)
        return
      }
      const crew = crewTurn(promptText(p.prompt), whole)
      if (crew && id !== undefined) {
        void runCrewTurn(id, sessionId, crew)
        return
      }
      // After the rounds of a job, which may quote what began it.
      const fromPhone = phoneTurn(promptText(p.prompt))
      if (fromPhone && id !== undefined) {
        void runAppTurn(id, sessionId, fromPhone)
        return
      }
      const made = madeTurn(promptText(p.prompt), {
        home: cwdBySession.get(sessionId) ?? '',
        told: [...told, whole].join('\n'),
        asksLike: ASKS_LIKE
      })
      if (made && id !== undefined) {
        void runAppTurn(id, sessionId, made)
        return
      }
      const toldAnswer = toldOf(promptText(p.prompt), told)
      if (toldAnswer !== null) {
        sayText(sessionId, toldAnswer)
        respond(id, { stopReason: 'end_turn' })
        return
      }
      const lookBack = LOOK_BACK_MARKER.exec(promptText(p.prompt))
      if (lookBack && id !== undefined) {
        void runLookBack(id, sessionId, lookBack[1])
        return
      }
      const suggest = SUGGEST_MARKER.exec(promptText(p.prompt))
      if (suggest && id !== undefined) {
        void runSuggest(id, sessionId, suggest[1])
        return
      }
      const team = teamTurn(promptText(p.prompt))
      if (team && id !== undefined) {
        void runTool(id, sessionId, 'crew_team_propose', team, teamSays)
        return
      }
      const teamIsMade = afterTheYes(promptText(p.prompt), whole)
      if (teamIsMade !== null) {
        sayText(sessionId, teamIsMade)
        respond(id, { stopReason: 'end_turn' })
        return
      }
      const remember = REMEMBER_MARKER.exec(promptText(p.prompt))
      if (remember && cwdBySession.has(sessionId)) {
        replyRemember(id, sessionId, remember[1])
        return
      }
      if (promptText(p.prompt).includes('[ELSEWHERE]')) {
        const text = toldOfElsewhere(p.prompt) || 'Nothing elsewhere.'
        notify('session/update', {
          sessionId,
          update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } }
        })
        respond(id, { stopReason: 'end_turn' })
        return
      }
      if (/\[RICH\]/.test(promptText(p.prompt))) {
        replyRichTurn(id, sessionId)
        return
      }
      const chars = replyChars(p.prompt)
      if (chars !== null) {
        replyLongTurn(id, sessionId, chars, promptText(p.prompt))
        return
      }
      const subagentSec = subagentSeconds(p.prompt)
      if (subagentSec !== null && id !== undefined) {
        runSubagentTurn(id, sessionId, subagentSec, backgroundTailSeconds(p.prompt))
        return
      }
      if (hasMarkerTurn(p.prompt) && id !== undefined) {
        runMarkerTurn(id, sessionId, promptText(p.prompt))
        return
      }
      const elicit = elicitationRequested(p.prompt)
      inFlightBySession.set(sessionId, {
        id: id!,
        sessionId,
        startedAt: Date.now(),
        chunks: 0,
        durationSec: durationSeconds(p.prompt),
        awaitingElicitation: elicit
      })
      if (elicit) {
        // Session-scoped form elicitation on the Devin wire: `sessionId`
        // sits flattened at the params top level (camelCase), `mode` is
        // the mode discriminator, `_meta` carries the allowOther flag.
        const elicitId = `elicit-${++nextElicitationId}`
        pendingElicitations.set(elicitId, { promptId: id!, sessionId })
        const line = JSON.stringify({
          jsonrpc: '2.0',
          id: elicitId,
          method: 'elicitation/create',
          params: {
            mode: 'form',
            sessionId,
            message: 'Which color should I use?',
            _meta: { 'cognition.ai/allowOther': true },
            requestedSchema: ELICIT_SCHEMA
          }
        })
        write(line)
      }
      if (promptText(p.prompt).includes('[USAGE]')) reportUsage(sessionId)
      const permissionDelaySec = permissionDelaySeconds(p.prompt)
      if (permissionDelaySec !== null) {
        if (permissionDelaySec === 0) requestPermission(sessionId)
        else setTimeout(() => requestPermission(sessionId), permissionDelaySec * 1000)
      }
      // Crash only when armed AND the marker is present: the host re-sends
      // the persisted open user turn verbatim on reopen (possibly on a
      // different session id), and a real crash is a one-time process
      // accident — the arm file is already consumed, so the replayed prompt
      // just runs a normal turn on the replacement agent.
      const crashAfterSec = crashAfterSeconds(p.prompt)
      if (crashAfterSec !== null && consumeCrashArm()) {
        // Die mid-turn without ever replying to session/prompt — the host
        // observes a dead child with an in-flight turn, same as a real crash.
        setTimeout(() => process.exit(1), Math.max(0, crashAfterSec * 1000))
      }
      if (promptText(p.prompt).includes('[DOCK]')) pushDock(sessionId)
      const asked = askKind(p.prompt)
      if (asked) {
        const askDelaySec = askDelaySeconds(p.prompt)
        if (askDelaySec === 0) ask(sessionId, asked)
        else {
          // A delayed request belongs to this turn: a cancel or the turn
          // ending first must not leave a stale request for the next one.
          setTimeout(() => {
            if (inFlightBySession.get(sessionId)?.id === id) ask(sessionId, asked)
          }, askDelaySec * 1000)
        }
      }
      break
    }
    case 'cancel':
    case 'session/cancel': {
      const sessionId = String(p.sessionId ?? 'unknown')
      const stopSubagent = subagentStops.get(sessionId)
      if (stopSubagent) {
        subagentStops.delete(sessionId)
        stopSubagent()
        break
      }
      const inFlight = inFlightBySession.get(sessionId)
      if (inFlight) {
        if (!inFlight.silent) sayText(sessionId, `[CANCELLED after ${inFlight.chunks} chunks]`)
        respond(inFlight.id, { stopReason: 'cancelled' })
        inFlightBySession.delete(sessionId)
        // A cancelled turn drops its held elicitation — a late client
        // response then finds no pending entry and is ignored.
        for (const [elicitId, pending] of pendingElicitations) {
          if (pending.sessionId === sessionId) pendingElicitations.delete(elicitId)
        }
      }
      // The server's CancelNotification carries no id — reply only when one
      // is present (a notification reply would be protocol noise).
      if (id !== undefined) respond(id, { stopReason: 'cancelled' })
      break
    }
    default:
      respond(id, {})
  }
}

process.stdin.setEncoding('utf8')
let buf = ''
process.stdin.on('data', (d: string) => {
  buf += d
  for (;;) {
    const nl = buf.indexOf('\n')
    if (nl < 0) break
    const line = buf.slice(0, nl).trim()
    buf = buf.slice(nl + 1)
    if (!line) continue
    try {
      wireLog(`IN: ${line}`)
      handle(JSON.parse(line))
    } catch {
      /* ignore malformed */
    }
  }
})

process.on('exit', (code) => {
  wireLog(`EXIT code=${code}`)
})
process.on('uncaughtException', (err) => {
  wireLog(`UNCAUGHT ${err.stack ?? String(err)}`)
  process.exit(1)
})
