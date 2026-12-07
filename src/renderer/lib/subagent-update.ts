/**
 * Structured sub-agent wake payload the host records on the wake prompt's
 * text block under ACP `_meta`. The plain text remains the agent-facing
 * prompt; this payload is the renderer's timeline event.
 */

export const SUBAGENT_UPDATE_META_KEY = 'troupe.dev/subagentUpdate'

interface SubagentUpdateItemBase {
  runId: string
  title: string
  agentName: string
  agentId?: string
  configId?: string
}

export interface SubagentSettledUpdateItem extends SubagentUpdateItemBase {
  kind: 'settled'
  state: 'completed' | 'failed' | 'cancelled'
  excerpt?: string
  error?: string
  branch?: string
  diffStat?: string
}

export interface SubagentMessageUpdateItem extends SubagentUpdateItemBase {
  kind: 'message'
  text: string
}

export interface SubagentQuestionUpdateItem extends SubagentUpdateItemBase {
  kind: 'question'
  questionId: string
  question: string
  options: string[]
}

export type SubagentUpdateItem =
  | SubagentSettledUpdateItem
  | SubagentMessageUpdateItem
  | SubagentQuestionUpdateItem

export interface SubagentUpdate {
  version: 1
  items: SubagentUpdateItem[]
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function requiredString(value: unknown): string | null {
  return typeof value === 'string' ? value : null
}

function optionalString(value: unknown): string | undefined | null {
  if (value === undefined) return undefined
  return typeof value === 'string' ? value : null
}

function parseBase(raw: Record<string, unknown>): SubagentUpdateItemBase | null {
  const runId = requiredString(raw.runId)
  const title = requiredString(raw.title)
  const agentName = requiredString(raw.agentName)
  const agentId = optionalString(raw.agentId)
  const configId = optionalString(raw.configId)
  if (runId === null || title === null || agentName === null) return null
  if (agentId === null || configId === null) return null
  const base: SubagentUpdateItemBase = { runId, title, agentName }
  if (agentId !== undefined) base.agentId = agentId
  if (configId !== undefined) base.configId = configId
  return base
}

function optionalStrings(
  raw: Record<string, unknown>,
  keys: readonly string[]
): Record<string, string> | null {
  const out: Record<string, string> = {}
  for (const key of keys) {
    const value = optionalString(raw[key])
    if (value === null) return null
    if (value !== undefined) out[key] = value
  }
  return out
}

function parseItem(raw: unknown): SubagentUpdateItem | null | 'unknown' {
  if (!isRecord(raw)) return null
  const base = parseBase(raw)
  if (!base)
    return raw.kind === 'settled' || raw.kind === 'message' || raw.kind === 'question'
      ? null
      : 'unknown'
  if (raw.kind === 'settled') {
    if (raw.state !== 'completed' && raw.state !== 'failed' && raw.state !== 'cancelled')
      return null
    const optional = optionalStrings(raw, ['excerpt', 'error', 'branch', 'diffStat'])
    if (!optional) return null
    return { kind: 'settled', ...base, state: raw.state, ...optional }
  }
  if (raw.kind === 'message') {
    const text = requiredString(raw.text)
    if (text === null) return null
    return { kind: 'message', ...base, text }
  }
  if (raw.kind === 'question') {
    const questionId = requiredString(raw.questionId)
    const question = requiredString(raw.question)
    if (
      questionId === null ||
      question === null ||
      !Array.isArray(raw.options) ||
      raw.options.some((option) => typeof option !== 'string')
    ) {
      return null
    }
    return {
      kind: 'question',
      ...base,
      questionId,
      question,
      options: raw.options as string[]
    }
  }
  return 'unknown'
}

function parseUpdateValue(raw: unknown): SubagentUpdate | null {
  if (!isRecord(raw) || raw.version !== 1 || !Array.isArray(raw.items)) return null
  const items: SubagentUpdateItem[] = []
  for (const rawItem of raw.items) {
    const item = parseItem(rawItem)
    if (item === null) return null
    if (item !== 'unknown') items.push(item)
  }
  return items.length > 0 ? { version: 1, items } : null
}

/**
 * Validate the wake metadata on raw ACP content blocks. This is a trust
 * boundary: malformed metadata renders the legacy prompt bubble (`null`);
 * items of a future/unknown kind are dropped so older clients keep the rest.
 */
export function parseSubagentUpdate(blocks: unknown[]): SubagentUpdate | null {
  if (!Array.isArray(blocks)) return null
  for (const block of blocks) {
    if (!isRecord(block)) continue
    const meta = block._meta
    if (!isRecord(meta)) continue
    if (!(SUBAGENT_UPDATE_META_KEY in meta)) continue
    return parseUpdateValue(meta[SUBAGENT_UPDATE_META_KEY])
  }
  return null
}
