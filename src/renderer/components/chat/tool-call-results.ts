/**
 * What Troupe's own MCP tools returned, read back from a settled tool call:
 * the user's answer to `ask_user` (kept on the transcript row once the live
 * question panel closes) and the run a `subagent_start` launched (so the
 * agent's call folds into the host's sub-agent card instead of showing twice).
 * Apps/rune `chat/tool_results.rs` ports these rules;
 * `tools/parity/vectors/tool-call.ts` pins both.
 */
import type { ToolCall } from '@/lib/acp-api'
import { nestingExceeds, PRETTY_JSON_MAX_DEPTH } from './tool-call-format'
import { troupeToolName } from './tool-call-names'

/** The host's `ask_user` result: `{answers, free_text, cancelled}`. */
export interface AskUserAnswer {
  /** Option labels the user picked. */
  answers: string[]
  /** What the user typed, or null. */
  freeText: string | null
  /** True when the user dismissed the question. */
  cancelled: boolean
}

type Json = Record<string, unknown>

/** How far into an agent's result envelope the tool's own JSON may sit. */
const RESULT_DEPTH = 4

/** Envelope keys an agent wraps an MCP tool result in (Codex `Ok`, MCP `content`, ...). */
const ENVELOPE_KEYS = ['structuredContent', 'content', 'Ok', 'result', 'output', 'text']

function parseObject(text: string): Json | null {
  const json = text.trim()
  if (!json.startsWith('{') || nestingExceeds(json, PRETTY_JSON_MAX_DEPTH)) return null
  try {
    const value: unknown = JSON.parse(json)
    return value && typeof value === 'object' && !Array.isArray(value) ? (value as Json) : null
  } catch {
    return null
  }
}

/** The first object in `value` (a JSON text, a text block, an envelope) that `accept` takes. */
function findIn<T>(value: unknown, accept: (obj: Json) => T | null, depth: number): T | null {
  if (depth < 0 || value == null) return null
  if (typeof value === 'string') {
    const obj = parseObject(value)
    return obj ? accept(obj) : null
  }
  if (Array.isArray(value)) {
    for (const item of value) {
      const found = findIn(item, accept, depth - 1)
      if (found !== null) return found
    }
    return null
  }
  if (typeof value !== 'object') return null
  const obj = value as Json
  const own = accept(obj)
  if (own !== null) return own
  for (const key of ENVELOPE_KEYS) {
    const found = findIn(obj[key], accept, depth - 1)
    if (found !== null) return found
  }
  return null
}

/** The tool's JSON result: its text content first, then its raw output. */
function findResult<T>(toolCall: ToolCall, accept: (obj: Json) => T | null): T | null {
  // A malformed update can carry a non-array `content` or `null` items; skip them and fall
  // back to `rawOutput`, as Rust `tool_results.rs` does.
  const content: unknown[] = Array.isArray(toolCall.content) ? toolCall.content : []
  for (const item of content) {
    if (!item || typeof item !== 'object') continue
    if ((item as { type?: unknown }).type !== 'content') continue
    const block = (item as { content?: { type?: string; text?: unknown } | null }).content
    if (block?.type !== 'text' || typeof block.text !== 'string') continue
    const obj = parseObject(block.text)
    const found = obj ? accept(obj) : null
    if (found !== null) return found
  }
  return findIn(toolCall.rawOutput, accept, RESULT_DEPTH)
}

function readAnswer(obj: Json): AskUserAnswer | null {
  const answers = obj.answers
  if (!Array.isArray(answers) && typeof obj.cancelled !== 'boolean') return null
  const picked = (Array.isArray(answers) ? answers : [])
    .filter((answer): answer is string => typeof answer === 'string')
    .map((answer) => answer.trim())
    .filter((answer) => answer.length > 0)
  const typed = typeof obj.free_text === 'string' ? obj.free_text.trim() : ''
  return { answers: picked, freeText: typed || null, cancelled: obj.cancelled === true }
}

/** The answer a settled Troupe `ask_user` call returned, or null. */
export function askUserAnswer(toolCall: ToolCall): AskUserAnswer | null {
  if (toolCall.status !== 'completed') return null
  if (troupeToolName(toolCall) !== 'ask_user') return null
  return findResult(toolCall, readAnswer)
}

/**
 * The line an answered `ask_user` row keeps under its question: the picked
 * options and typed text, "Dismissed" when the user closed it, or null.
 */
export function askUserAnswerLine(answer: AskUserAnswer | null): string | null {
  if (!answer) return null
  if (answer.cancelled) return 'Dismissed'
  const parts = answer.freeText ? [...answer.answers, answer.freeText] : answer.answers
  return parts.length > 0 ? parts.join(', ') : null
}

/** The run id a settled Troupe `subagent_start` call launched, or null. */
export function subagentStartRunId(toolCall: ToolCall): string | null {
  if (toolCall.status !== 'completed') return null
  if (troupeToolName(toolCall) !== 'subagent_start') return null
  return findResult(toolCall, (obj) => {
    const id = obj.subagentId
    return typeof id === 'string' && id.trim().length > 0 ? id.trim() : null
  })
}

/** The host's sub-agent card id for an orchestrated run (`RunId::dispatch_id`). */
export function subagentDispatchId(runId: string): string {
  return `termul-subagent:${runId}`
}
