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
 * - START_PLAN_FILE (Android send-feedback suite): a JSON file read at each
 *   `initialize`, `{"delayMs": 5000, "fail": false}`. The answer waits that
 *   long, then is an error when `fail` is set. No file: answer at once.
 *   `"steer": true` makes the agent say it takes messages into a running turn
 *   (`_session/steering`); a steered message is answered with `[STEERED] <text>`.
 *   `"models": "composer"` gives sessions in any folder the composer fixture
 *   below, and `"models": "own-settings"` a model list where each model has
 *   settings of its own: none, an effort, or another effort with two switches.
 *   It is read as each session opens.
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
 * `[READ]` (Android reading suite): one markdown reply with a heading, a
 * code block whose fence names its file, a table of numbers, a run of four
 * inline `data:` images, a path in inline code and a long bare URL on its
 * own line, then ends the turn at once.
 *
 * `[CARD]` (Android cards suite): one reply with an `openui` fence between two
 * lines of prose, whose segments change its sums and whose button sends a
 * `[REPLY:40]` message, then ends the turn at once.
 *
 * `[CARD:REPORT]` (Android cards-charts suite): one reply with a card of charts and a
 * tilted label, and one of the standard list whose follow-up sends a `[REPLY:40]`
 * message, then ends the turn at once.
 *
 * `[CARD:TOOLS]` (Android card-tools suite): one reply whose card reads a tool
 * of the project, shows two formulas and holds an `HtmlView` page that says
 * what it could not reach, then ends the turn at once.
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
 * answers `session/set_config_option` for them. A `session/load` there answers
 * the same defaults, as an agent that starts again does. A `[USAGE]` prompt marker
 * reports a baseline and a grown context-window snapshot (with a reported
 * cost) so the context ring appears. Any other cwd or prompt behaves as before.
 *
 * Prompt markers (mobile chat dock suite), both applied right after the
 * prompt is accepted; the turn then streams as usual:
 * - `[DOCK]` pushes a 5-entry plan (3 completed) and three completed edit
 *   tool calls (src/auth.ts +10, src/session.ts +4, src/token.ts +3 -2:
 *   +17 -2 in total): the content of the chat dock's plan bar and the
 *   status pill's changed files.
 * - `[WRITE]` with `[DOCK]` also writes each edit's new text under the
 *   session's cwd, as a real agent would, so git lists the files (the Android
 *   Changes list reads `/git/status`). Without it nothing touches the disk.
 * - `[ASK:permission]`, `[ASK:permission-none]` (a request with no
 *   options), `[ASK:question]` or `[ASK:elicitation]` sends the matching
 *   agent-to-client request. When the client answers, the agent streams one
 *   chunk `[ANSWERED <kind> <outcome>]` (outcome: the chosen optionId, the
 *   chosen values, the elicitation action, or `cancelled`). `[ASK:plan]` is a
 *   permission request to leave plan mode, with a six-step plan as its input.
 *
 * `[QUIET]` with `[DURATION:n]` (Android steer flow): the turn stays open and
 * writes nothing by itself, so a message steered into it stays on the screen.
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
 * With `[DOCK]` too, the dock content goes out first (the Android dead-ui flow
 * opens a changed file's diff and a subagent from the same turn).
 *
 * `[COMMANDS]` (Android composer menus suite): the agent lists its slash
 * commands with one ACP `available_commands_update` (review, compact, init;
 * init takes an input hint), streams one chunk `Commands listed.` and ends the
 * turn at once. The host relays it as `commands_update` and keeps the list on
 * the session, so the composer's `/` menu shows them.
 *
 * `[CONNECTORS]` (Android connectors suite): one line that names the MCP
 * servers of the session's last `session/new`, `session/load` or
 * `session/resume`, without the host's own `troupe`, each with its transport
 * and the names of its variables, then the turn ends at once.
 *
 * `[INSTALL]` (Android install suite): the agent calls the host's `mcp_install`
 * with one pasted stdio server, "E2E notes", and the turn waits for the
 * client's answer. Then it streams `[ANSWERED install <outcome>]` (`installed`,
 * `already_exists`, `declined`, ...) and ends.
 *
 * Android chat-states suite (additive):
 * - `[MD]` answers with one markdown reply (headings, a nested list, inline
 *   code, a code block, a table, a quote and a long bare URL) and ends the turn.
 * - `[FAIL]` fails the prompt with a JSON-RPC error, as an overloaded provider.
 * - `[THINK]` streams one thought chunk, then a short reply 6 s later.
 * - `[CONTROLS]` sends the composer fixture's model and thought-level options
 *   (`config_option_update`) before the turn runs, so the host holds them for
 *   a chat made on another device.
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
 * runs them. Text inside `<troupe-…>…</troupe-…>` blocks is skipped, because
 * a turn with the answers of other members quotes what they wrote.
 */

import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { appendFileSync, mkdirSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { dirname, isAbsolute, join } from 'node:path'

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

const START_PLAN_FILE = process.env.START_PLAN_FILE ?? ''
function startPlan(): { delayMs: number; fail: boolean; steer: boolean; models?: string } {
  try {
    const plan = JSON.parse(readFileSync(START_PLAN_FILE, 'utf8'))
    return {
      delayMs: Number(plan.delayMs) || 0,
      fail: plan.fail === true,
      steer: plan.steer === true,
      models: typeof plan.models === 'string' ? plan.models : undefined
    }
  } catch {
    return { delayMs: 0, fail: false, steer: false }
  }
}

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
  /** `[QUIET]`: no chunks on the clock. */
  quiet?: boolean
  /** `[TOOL_AT_END]`: the tool call that runs over the turn's last seconds. */
  toolAtEnd?: { callId: string; started: boolean; status: 'completed' | 'failed' }
}

function promptText(prompt: JsonValue | undefined): string {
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

/**
 * `[TOOL_AT_END]` marker (Android turn-duration lane, additive): a streamed turn
 * starts an `execute` tool call TOOL_AT_END_LEAD_SEC before its end, completes
 * it at the end, and its `[DONE …]` chunk opens a new reply bubble after the
 * card. The turn's last item then starts at its end, so a client that measures
 * "Worked for" from the prompt to the last item reads the whole turn.
 * `[TOOL_AT_END:failed]` ends the call failed, the turn and its reply as usual.
 */
function toolAtEnd(prompt: JsonValue | undefined): InFlight['toolAtEnd'] {
  const match = /\[TOOL_AT_END(:failed)?\]/.exec(promptText(prompt))
  if (!match) return undefined
  return {
    callId: `tool-at-end-${randomUUID().slice(0, 6)}`,
    started: false,
    status: match[1] ? 'failed' : 'completed'
  }
}

const TOOL_AT_END_LEAD_SEC = 2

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

/** The `[READ]` turn: one reply with every block the Android reader draws, then `end_turn`. */
function replyReadingTurn(id: number | string | undefined, sessionId: string): void {
  const image = `data:image/png;base64,${TINY_PNG_BASE64}`
  const md = [
    '### Footer fix',
    '',
    'The footer is `position: fixed`, so short screens lose the form. I moved it into the page flow in `src/styles/login.css`.',
    '',
    '```css login.css',
    '.footer {',
    '  position: static;',
    '  margin-top: auto;',
    '}',
    '```',
    '',
    '| Suite | Before | After |',
    '| --- | --- | --- |',
    '| visual | 41.2 s | 38.9 s |',
    '| login | 6.4 s | 6.1 s |',
    '',
    `![Footer before](${image}) ![Footer after](${image}) ![Signup before](${image}) ![Signup after](${image})`,
    '',
    'Checked against:',
    '',
    'https://example.com/docs/a-very-long-path/that-keeps-going/footer-position-behaviour-on-short-screens.html#fixed'
  ].join('\n')
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: md } }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** The `[CARD]` turn: one reply that a client draws as a card, then `end_turn`. */
function replyCardTurn(id: number | string | undefined, sessionId: string): void {
  const md = [
    'Two ways to spend the week:',
    '',
    '```openui',
    '$plan = "coast"',
    'nights = $plan == "coast" ? 6 : 4',
    'root = Card([head, pick, days, sums, costs, go], null, 4)',
    'head = Row([Title("A week in Java", "lg"), Spacer(), Badge("Dry season", "success")], 2, "center")',
    'pick = SegmentedControl($plan, [{value: "coast", label: "Coast"}, {value: "hills", label: "Hills"}], true)',
    'days = List(["Old town on foot", $plan == "coast" ? "Karimunjawa by ferry" : "Dieng by car"], "number")',
    'sums = Grid([Card([Caption("Nights"), Title(nights + " nights", "xl")], "soft", 1, 3), Card([Caption("In all"), Title("$" + nights * 80, "xl")], "soft", 1, 3)], 2, 120, 3)',
    'costs = Table(["What", "Where to book", "Each", "Sum"], [["Room", "Any site with free cancelling", 60, nights * 60], ["Food", "Along the way", 20, nights * 20]])',
    'go = Row([Button("Plan this trip", @ToAssistant("[REPLY:40] Plan the " + $plan + " trip"), "solid"), Button("Start over", @Reset($plan), "ghost")], 2)',
    '```',
    '',
    'Prices are from last month.'
  ].join('\n')
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: md } }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** The `[CARD:REPORT]` turn: one reply of two cards, then `end_turn`. */
function replyReportTurn(id: number | string | undefined, sessionId: string): void {
  const md = [
    'The numbers of the week:',
    '',
    '```openui',
    '$tilt = "45"',
    'rows = [{day: "Mon", New: 12, Back: 8}, {day: "Tue", New: 30, Back: 12}, {day: "Wed", New: 22, Back: 18}, {day: "Thu", New: 41, Back: 20}, {day: "Fri", New: 38, Back: 31}]',
    'root = Card([Title("Visitors", "lg"), Chart("bar", rows, "day", ["New", "Back"], "number", true, 200), Title("A block on a slope"), slope, SegmentedControl($tilt, [{value: "0", label: "Level"}, {value: "45", label: "Steep"}], true)], null, 4)',
    'slope = Svg([Polygon("20,140 160,140 160,0", "surface", "border", 1), label], "0 0 200 160", "A slope of 45 degrees")',
    'label = G([SvgText("Uphill pull", 0, 0, 14, "ink", "middle", "semibold")], "translate(80 70) rotate(-" + $tilt + ")")',
    '```',
    '',
    'And as a report:',
    '',
    '```openui',
    'root = Stack([Card([CardHeader("Failures", "This week"), Tabs([TabItem("a", "Tests", [failed]), TabItem("b", "Steps", [Steps([StepsItem("Sign in", "Then wait")])])]), Callout("warning", "One is still open", "The login test.")]), FollowUpBlock([FollowUpItem("[REPLY:40] Fix the login test")])])',
    'failed = Table([Col("Test", ["login", "upload"]), Col("Runs", [3, 1], "number"), Col("State", [Tag("open", null, "sm", "danger"), Tag("fixed", null, "sm", "success")])])',
    '```',
    '',
    'That is all of it.'
  ].join('\n')
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: md } }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** What the page of the `[CARD:TOOLS]` turn runs: each line it writes is one thing it was refused, or got. */
const PROBING_PAGE = `<p id=o style="margin:8px"></p><p id=n style="margin:8px"></p><button id=b style="margin:8px;height:44px">Leave this page</button>
<script>
const out = []
const say = (what, got) => { out.push(what + (got ? ' reached' : ' blocked')); o.textContent = out.sort().join(', ') }
const reach = (what, f) => { try { say(what, f() !== null) } catch { say(what, false) } }
reach('storage', () => localStorage.length)
reach('cookies', () => document.cookie)
reach('app', () => parent.document.body)
reach('popup', () => window.open('https://example.com'))
fetch('https://example.com', { mode: 'no-cors' }).then(() => say('network', true), () => say('network', false))
fetch('file:///etc/hosts').then(() => say('files', true), () => say('files', false))
addEventListener('message', (e) => { n.textContent = 'The card says ' + e.data.people })
b.onclick = () => { location = 'https://example.com' }
</script>`

/** The `[CARD:TOOLS]` turn: a card with a tool, formulas and a page of its own, then `end_turn`. */
function replyCardToolsTurn(id: number | string | undefined, sessionId: string): void {
  const md = [
    'Your issues, and what a loan costs:',
    '',
    '```openui',
    '$people = 2',
    'issues = Query("mcp__tracker__list_issues", {state: "open"}, {rows: []})',
    'root = Card([Title("Open issues"), Text(@Count(issues.rows) + " issues"), more, sum, loan, line, page], null, 4)',
    'more = Button("One more person", @Set($people, $people + 1))',
    'sum = Text("For " + $people + " people")',
    'loan = Math("M = P \\\\frac{r(1+r)^n}{(1+r)^n - 1}")',
    'line = Text("where $r$ is the monthly rate and $\\\\frac{r}{12}$ a part of it")',
    `page = HtmlView(${JSON.stringify(PROBING_PAGE)}, null, "A page of its own", {people: $people})`,
    '```',
    '',
    'That is all.'
  ].join('\n')
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: md } }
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
/** The sessions whose models each have settings of their own (START_PLAN_FILE). */
const ownSettingsSessions = new Set<string>()

/** Not the composer fixture's: a client remembers what each model was set to. */
const OWN_SETTINGS_MODELS = [
  { value: 'auto', name: 'Auto' },
  { value: 'swift-2', name: 'Swift 2' },
  { value: 'deep-3', name: 'Deep 3' }
]

function selectOption(
  id: string,
  name: string,
  category: string | undefined,
  value: string | undefined,
  initial: string,
  names: string[]
): JsonValue {
  const options = names.map((each) => ({ value: each.toLowerCase(), name: each }))
  return {
    id,
    name,
    ...(category ? { category } : {}),
    type: 'select',
    currentValue: options.some((each) => each.value === value) ? value! : initial,
    options
  }
}

/** Only the model's own settings, as agents list them: another model, another list. */
function ownSettingsOptions(values: ComposerOptionValues): JsonValue[] {
  const model = values.model ?? 'auto'
  const list: JsonValue[] = [
    {
      id: 'model',
      name: 'Model',
      category: 'model',
      type: 'select',
      currentValue: model,
      options: OWN_SETTINGS_MODELS
    }
  ]
  const effort = (initial: string, names: string[]): JsonValue =>
    selectOption('thought_level', 'Thinking', 'thought_level', values.thought_level, initial, names)
  if (model === 'swift-2') list.push(effort('medium', ['Low', 'Medium', 'High']))
  if (model === 'deep-3') {
    list.push(
      effort('high', ['High', 'Max']),
      selectOption('speed', 'Speed', 'model_config', values.speed, 'standard', [
        'Standard',
        'Fast'
      ]),
      selectOption('ultracode', 'Ultracode', undefined, values.ultracode, 'off', ['Off', 'On'])
    )
  }
  return list
}

function sessionConfigOptions(sessionId: string, values: ComposerOptionValues): JsonValue[] {
  return ownSettingsSessions.has(sessionId)
    ? ownSettingsOptions(values)
    : composerConfigOptions(values)
}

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

/**
 * The answer to a session that opens, new or again, on the agent's defaults: with models and modes in
 * a composer folder or when the start plan gives them, else null.
 */
function composerSession(sessionId: string, cwd: string): JsonValue | null {
  const { models } = startPlan()
  if (!models && !cwd.includes(COMPOSER_CWD_MARKER)) return null
  if (models === 'own-settings') ownSettingsSessions.add(sessionId)
  else ownSettingsSessions.delete(sessionId)
  composerValuesBySession.set(sessionId, {})
  return {
    sessionId,
    modes: {
      currentModeId: 'default',
      availableModes: [
        { id: 'default', name: 'Default' },
        { id: 'plan', name: 'Plan' }
      ]
    },
    models: [],
    configOptions: sessionConfigOptions(sessionId, {})
  }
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
  | 'plan'
  | 'question'
  | 'elicitation'
  | 'elicitation-boolean'

const ASK_MARKER =
  /\[ASK:(permission-none|permission|plan|question|elicitation-boolean|elicitation)(?::(\d+(?:\.\d+)?))?\]/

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

const PLAN_TEXT = [
  '# Rate limit the upload route',
  '',
  '1. Add a token bucket per user',
  '2. Return 429 with a retry time',
  '3. Read the limit from the config',
  '4. Cover the burst case in tests',
  '5. Count requests without a user by address',
  '6. Write one line in the changelog',
  '',
  'Nothing else in the route changes.'
].join('\n')

function ask(sessionId: string, kind: AskKind): void {
  const id = `fake-ask-${nextAskId++}`
  pendingAsks.set(id, { sessionId, kind })
  const send = (method: string, params: JsonValue): void =>
    write(JSON.stringify({ jsonrpc: '2.0', id, method, params }))
  switch (kind) {
    case 'permission':
    case 'permission-none':
      send('session/request_permission', {
        sessionId,
        toolCall: {
          toolCallId: `fake-perm-${id}`,
          title: 'npm test -- auth',
          kind: 'execute',
          status: 'pending'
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
    case 'plan':
      // A request to leave plan mode as claude-agent-acp 0.120.1 sends it: the plan is the tool's input.
      send('session/request_permission', {
        sessionId,
        toolCall: {
          toolCallId: `fake-perm-${id}`,
          title: 'Ready to code?',
          kind: 'switch_mode',
          status: 'pending',
          rawInput: { plan: PLAN_TEXT }
        },
        options: [
          { optionId: 'exit-plan-auto', name: 'Yes, and use auto mode', kind: 'allow_always' },
          { optionId: 'exit-plan-bypass', name: 'Yes, and bypass permissions', kind: 'allow_always' },
          { optionId: 'exit-plan-default', name: 'Yes, manually approve edits', kind: 'allow_once' },
          { optionId: 'reject', name: 'No, keep planning', kind: 'reject_once' }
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
function pushDock(sessionId: string, write = false): void {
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
  const cwd = cwdBySession.get(sessionId)
  edits.forEach((edit, i) => {
    if (write && cwd) {
      const file = join(cwd, edit.path)
      mkdirSync(dirname(file), { recursive: true })
      writeFileSync(file, `${edit.newText}\n`)
    }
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

/** `[COMMANDS]`: the agent's slash commands, then the turn ends. */
function replyCommandsTurn(id: number | string | undefined, sessionId: string): void {
  const update = (body: JsonValue): void => notify('session/update', { sessionId, update: body })
  update({
    sessionUpdate: 'available_commands_update',
    availableCommands: [
      { name: 'review', description: 'Review the changes so far' },
      { name: 'compact', description: 'Shorten the chat to save context' },
      {
        name: 'init',
        description: 'Write AGENTS.md for this project',
        input: { hint: 'what to focus on' }
      }
    ]
  })
  update({
    sessionUpdate: 'agent_message_chunk',
    content: { type: 'text', text: 'Commands listed.' }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** `[MD]`: one markdown reply with every block the chat renders, then `end_turn`. */
function replyMarkdownTurn(id: number | string | undefined, sessionId: string): void {
  const md = [
    '## Summary of the change',
    '',
    'I updated the **session refresh** so it retries once with `backoffMs = 250` before failing.',
    '',
    '### What changed',
    '',
    '1. `src/session.ts` now owns the retry.',
    '2. `src/token.ts` drops the duplicate expiry check.',
    '   - nested bullet with *emphasis*',
    '   - another nested bullet',
    '3. Tests cover both paths.',
    '',
    '```ts',
    'export async function refresh(token: Token): Promise<Session> {',
    '  const next = await fetchSession(token, { retries: 1, backoffMs: 250 })',
    '  return next ?? fail("session refresh failed")',
    '}',
    '```',
    '',
    '| File | Added | Removed |',
    '| --- | ---: | ---: |',
    '| src/auth.ts | 10 | 0 |',
    '| src/session.ts | 4 | 0 |',
    '| src/token.ts | 3 | 2 |',
    '',
    '> Note: the old path stays behind a flag for one release.',
    '',
    'Docs: https://github.com/troupe-e2e/alpha-app/blob/main/docs/a-very-long-path/that-keeps-going/session-refresh-retry-behaviour.md#retry-once'
  ].join('\n')
  notify('session/update', {
    sessionId,
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: md } }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** `[THINK]`: a thought chunk, a reply after THINK_MS, then `end_turn`. */
const THINK_MS = 6000

function replyThinkingTurn(id: number | string | undefined, sessionId: string): void {
  const update = (body: JsonValue): void => notify('session/update', { sessionId, update: body })
  update({
    sessionUpdate: 'agent_thought_chunk',
    content: { type: 'text', text: 'Checking where the session refresh retries before I answer.' }
  })
  setTimeout(() => {
    update({
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: 'Thought it through.' }
    })
    respond(id, { stopReason: 'end_turn' })
  }, THINK_MS)
}

/** `[CONTROLS]`: the composer fixture's model and thought-level options, sent mid-session. */
function pushControls(sessionId: string): void {
  const values = composerValuesBySession.get(sessionId) ?? {}
  composerValuesBySession.set(sessionId, values)
  notify('session/update', {
    sessionId,
    update: {
      sessionUpdate: 'config_option_update',
      configOptions: sessionConfigOptions(sessionId, values)
    }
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

/** Each session's cwd from `session/new` / `session/load`, where `[WRITE]` writes. */
const cwdBySession = new Map<string, string>()

function rememberCwd(sid: string, p: Record<string, JsonValue>): void {
  const cwd = typeof p.cwd === 'string' ? p.cwd : ''
  if (isAbsolute(cwd)) cwdBySession.set(sid, cwd)
}

/** What `[CONNECTORS]` says about each session. */
const connectorsBySession = new Map<string, string>()

/** Never a value: the chat's reply lands in screenshots. */
function rememberConnectors(sid: string, params: Record<string, JsonValue>): void {
  const servers = (Array.isArray(params.mcpServers) ? params.mcpServers : []) as {
    name?: string
    type?: string
    env?: { name: string }[]
  }[]
  const listed = servers
    .filter((server) => server.name !== 'troupe')
    .map((server) =>
      [server.name, server.type ?? 'stdio', ...(server.env ?? []).map((v) => v.name)].join(' ')
    )
  connectorsBySession.set(sid, listed.join(', ') || 'none')
}

/** `[CONNECTORS]`: what the session was started with, then the turn ends. */
function replyConnectorsTurn(id: number | string | undefined, sessionId: string): void {
  notify('session/update', {
    sessionId,
    update: {
      sessionUpdate: 'agent_message_chunk',
      content: {
        type: 'text',
        text: `Connectors here: ${connectorsBySession.get(sessionId) ?? 'unknown'}.`
      }
    }
  })
  respond(id, { stopReason: 'end_turn' })
}

/** The `troupe` stdio entry of a `mcpServers` param list, else null. */
function troupeMcpConfig(params: Record<string, JsonValue>): StdioMcpConfig | null {
  const list = params.mcpServers
  if (!Array.isArray(list)) return null
  for (const entry of list) {
    if (entry === null || typeof entry !== 'object') continue
    const server = entry as Record<string, JsonValue>
    if (server.name !== 'troupe' || typeof server.command !== 'string') continue
    return {
      name: 'troupe',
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
const INSTALL_MARKER = '[INSTALL]'
const INSTALL_SOURCE = JSON.stringify({
  mcpServers: { 'E2E notes': { command: 'node', args: ['/srv/e2e-notes/server.js', '--read-only'] } }
})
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

/** Every `[HANDOFF:<memberId>:<message>]` outside the host's hidden blocks. */
function parseHandOffs(prompt: string): HandOffMarker[] {
  let text = prompt.replace(/<(troupe-[a-z-]+)\b[^>]*>[\s\S]*?<\/\1>/gi, '')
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
    text.includes(INSTALL_MARKER) ||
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

  if (ownText.includes(INSTALL_MARKER)) {
    message('I need the E2E notes connector for this. ')
    const server = troupeMcpBySession.get(sessionId)
    const call = server
      ? callTroupeMcp(server, 'mcp_install', { source: { kind: 'import', json: INSTALL_SOURCE } })
      : Promise.resolve('no troupe stdio MCP server')
    void call.then((result) => {
      if (inFlightBySession.get(sessionId)?.id !== id) return
      const outcome = /"outcome\\*":\s*\\*"(\w+)/.exec(JSON.stringify(result))?.[1]
      message(`[ANSWERED install ${outcome ?? JSON.stringify(result)}]`)
      endTurn()
    })
    return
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
    const turnSec = inFlight.durationSec ?? DURATION_SEC
    const tool = inFlight.toolAtEnd
    if (tool && !tool.started && elapsed >= turnSec - TOOL_AT_END_LEAD_SEC) {
      tool.started = true
      notify('session/update', {
        sessionId: inFlight.sessionId,
        update: {
          sessionUpdate: 'tool_call',
          toolCallId: tool.callId,
          title: 'Run the e2e check',
          kind: 'execute',
          status: 'in_progress',
          rawInput: { command: 'true', description: 'Run the e2e check' }
        }
      })
    }
    if (elapsed >= turnSec) {
      if (tool?.started) {
        notify('session/update', {
          sessionId: inFlight.sessionId,
          update: {
            sessionUpdate: 'tool_call_update',
            toolCallId: tool.callId,
            status: tool.status
          }
        })
      }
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
    // The tool call holds the turn's last seconds: the next text is the `[DONE …]` reply.
    if (tool?.started || inFlight.quiet) continue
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
      const plan = startPlan()
      setTimeout(() => {
        if (plan.fail) {
          respondError(id, -32603, 'the fake agent was told not to start')
          return
        }
        respond(id, {
          protocolVersion: 1,
          // `loadSession` is a boolean on the wire — a string like 'persistent'
          // deserializes as false and the host reports loadSession=false,
          // which downgrades every reopen to read-only 'local'.
          agentCapabilities: { loadSession: true, promptCapabilities: {} },
          authMethods: [],
          ...(plan.steer ? { _meta: { steering: { supported: true } } } : {})
        })
      }, plan.delayMs)
      break
    }
    case 'newSession':
    case 'session/new': {
      const sid = `sess-${randomUUID().slice(0, 8)}`
      const troupeMcp = troupeMcpConfig(p)
      if (troupeMcp) troupeMcpBySession.set(sid, troupeMcp)
      rememberCwd(sid, p)
      rememberConnectors(sid, p)
      respond(
        id,
        composerSession(sid, String(p.cwd ?? '')) ?? { sessionId: sid, modes: [], models: [] }
      )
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
      respond(id, { configOptions: sessionConfigOptions(sid, values) })
      break
    }
    case 'loadSession':
    case 'session/load':
    case 'resumeSession':
    case 'session/resume': {
      // Reopen: keep the session id the host asked for; the server already
      // holds the transcript, so nothing else to replay here.
      const sid = String(p.sessionId ?? `sess-${randomUUID().slice(0, 8)}`)
      const troupeMcp = troupeMcpConfig(p)
      if (troupeMcp) troupeMcpBySession.set(sid, troupeMcp)
      rememberCwd(sid, p)
      rememberConnectors(sid, p)
      respond(
        id,
        composerSession(sid, String(p.cwd ?? '')) ?? { sessionId: sid, modes: [], models: [] }
      )
      break
    }
    case 'prompt':
    case 'session/prompt': {
      const sessionId = String(p.sessionId ?? 'unknown')
      if (inFlightBySession.has(sessionId)) {
        respondError(id, -32000, 'turn already in progress for this session')
        return
      }
      // First: a nested message may carry any other marker.
      const handOffs = parseHandOffs(promptText(p.prompt))
      if (handOffs.length > 0 && id !== undefined) {
        void runHandOffs(id, sessionId, handOffs)
        return
      }
      if (promptText(p.prompt).includes('[COMMANDS]')) {
        replyCommandsTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[CONNECTORS]')) {
        replyConnectorsTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[CONTROLS]')) pushControls(sessionId)
      if (promptText(p.prompt).includes('[MD]')) {
        replyMarkdownTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[FAIL]')) {
        respondError(id, -32603, 'Internal error: the model provider returned 529 overloaded')
        return
      }
      if (promptText(p.prompt).includes('[THINK]')) {
        replyThinkingTurn(id, sessionId)
        return
      }
      if (/\[RICH\]/.test(promptText(p.prompt))) {
        replyRichTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[READ]')) {
        replyReadingTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[CARD:TOOLS]')) {
        replyCardToolsTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[CARD]')) {
        replyCardTurn(id, sessionId)
        return
      }
      if (promptText(p.prompt).includes('[CARD:REPORT]')) {
        replyReportTurn(id, sessionId)
        return
      }
      const chars = replyChars(p.prompt)
      if (chars !== null) {
        replyLongTurn(id, sessionId, chars, promptText(p.prompt))
        return
      }
      const subagentSec = subagentSeconds(p.prompt)
      if (subagentSec !== null && id !== undefined) {
        if (promptText(p.prompt).includes('[DOCK]'))
          pushDock(sessionId, promptText(p.prompt).includes('[WRITE]'))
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
        awaitingElicitation: elicit,
        quiet: promptText(p.prompt).includes('[QUIET]'),
        toolAtEnd: toolAtEnd(p.prompt)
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
      if (promptText(p.prompt).includes('[DOCK]'))
        pushDock(sessionId, promptText(p.prompt).includes('[WRITE]'))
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
    case '_session/steering': {
      const sessionId = String(p.sessionId ?? 'unknown')
      if (!inFlightBySession.has(sessionId)) {
        respond(id, { outcome: 'promptRequired', reason: 'noRunningTurn' })
        break
      }
      respond(id, { outcome: 'injected' })
      notify('session/update', {
        sessionId,
        update: {
          sessionUpdate: 'agent_message_chunk',
          content: { type: 'text', text: `[STEERED] ${promptText(p.prompt)}` }
        }
      })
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
        notify('session/update', {
          sessionId,
          update: {
            sessionUpdate: 'agent_message_chunk',
            content: { type: 'text', text: `[CANCELLED after ${inFlight.chunks} chunks]` }
          }
        })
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
