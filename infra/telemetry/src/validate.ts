import catalogJson from './catalog.json'

export type PropertyType =
  | 'string'
  | 'semver'
  | 'integer'
  | 'number'
  | 'boolean'
  | readonly string[]
export type Catalog = ReadonlyMap<string, ReadonlyMap<string, PropertyType>>
export type PropertyValue = string | number | boolean

export interface IngestEvent {
  event: string
  distinct_id: string
  uuid: string
  timestamp: string
  properties: Record<string, PropertyValue>
}

export type RejectReason =
  | 'body_too_large'
  | 'invalid_json'
  | 'invalid_shape'
  | 'empty_batch'
  | 'batch_too_large'
  | 'unknown_event'
  | 'unknown_property'
  | 'invalid_property'
  | 'string_too_long'
  | 'timestamp_out_of_range'

export type ParseResult =
  | { ok: true; events: IngestEvent[] }
  | { ok: false; reason: RejectReason; index?: number }

export const MAX_BODY_BYTES = 256 * 1024
export const MAX_EVENTS = 50
export const MAX_STRING_LENGTH = 512
const MAX_EVENT_AGE_MS = 30 * 24 * 60 * 60 * 1000
const MAX_EVENT_LEAD_MS = 24 * 60 * 60 * 1000

const SCALAR_TYPES = new Set(['string', 'semver', 'integer', 'number', 'boolean'])
const EVENT_FIELDS = new Set(['event', 'distinct_id', 'uuid', 'timestamp', 'properties'])
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
const SEMVER = /^\d{1,5}\.\d{1,5}\.\d{1,8}(?:-(?:alpha|beta|rc|nightly|dev)(?:\.\d{1,8})?)?$/
const ISO_TIMESTAMP =
  /^(\d{4})-(\d{2})-(\d{2})T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})$/

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function parsePropertyType(raw: unknown, where: string): PropertyType {
  if (typeof raw === 'string' && SCALAR_TYPES.has(raw)) return raw as PropertyType
  if (Array.isArray(raw) && raw.length > 0 && raw.every((v) => typeof v === 'string')) {
    return raw as string[]
  }
  throw new Error(`catalog: ${where} has an invalid type`)
}

export function parseCatalog(raw: unknown): Catalog {
  if (!isRecord(raw)) throw new Error('catalog: root must be an object')
  const catalog = new Map<string, ReadonlyMap<string, PropertyType>>()
  for (const [event, props] of Object.entries(raw)) {
    if (!isRecord(props)) throw new Error(`catalog: ${event} must map keys to types`)
    const types = new Map<string, PropertyType>()
    for (const [key, type] of Object.entries(props)) {
      types.set(key, parsePropertyType(type, `${event}.${key}`))
    }
    catalog.set(event, types)
  }
  return catalog
}

export const CATALOG = parseCatalog(catalogJson)

function matchesType(type: PropertyType, value: unknown): value is PropertyValue {
  if (typeof type !== 'string') return typeof value === 'string' && type.includes(value)
  switch (type) {
    case 'string':
      return typeof value === 'string'
    case 'semver':
      return typeof value === 'string' && SEMVER.test(value)
    case 'boolean':
      return typeof value === 'boolean'
    case 'integer':
      return Number.isSafeInteger(value)
    case 'number':
      return typeof value === 'number' && Number.isFinite(value)
  }
}

function parseTimestamp(raw: unknown): number | null {
  const match = typeof raw === 'string' ? ISO_TIMESTAMP.exec(raw) : null
  if (!match) return null
  const [year, month, day] = match.slice(1, 4).map(Number) as [number, number, number]
  const calendar = new Date(Date.UTC(year, month - 1, day))
  if (calendar.getUTCMonth() !== month - 1 || calendar.getUTCDate() !== day) return null
  const ms = Date.parse(match[0])
  return Number.isNaN(ms) ? null : ms
}

function parseEvent(
  raw: unknown,
  catalog: Catalog,
  now: number
): { ok: true; event: IngestEvent } | { ok: false; reason: RejectReason } {
  if (!isRecord(raw)) return { ok: false, reason: 'invalid_shape' }
  if (Object.keys(raw).some((field) => !EVENT_FIELDS.has(field))) {
    return { ok: false, reason: 'invalid_shape' }
  }
  const { event, distinct_id, uuid, timestamp, properties = {} } = raw
  if (typeof event !== 'string') return { ok: false, reason: 'invalid_shape' }
  const allowed = catalog.get(event)
  if (!allowed) return { ok: false, reason: 'unknown_event' }
  if (typeof distinct_id !== 'string' || !UUID.test(distinct_id)) {
    return { ok: false, reason: 'invalid_shape' }
  }
  if (typeof uuid !== 'string' || !UUID.test(uuid)) return { ok: false, reason: 'invalid_shape' }
  const ms = parseTimestamp(timestamp)
  if (ms === null) return { ok: false, reason: 'invalid_shape' }
  if (ms < now - MAX_EVENT_AGE_MS || ms > now + MAX_EVENT_LEAD_MS) {
    return { ok: false, reason: 'timestamp_out_of_range' }
  }
  if (!isRecord(properties)) return { ok: false, reason: 'invalid_shape' }
  const props: Record<string, PropertyValue> = {}
  for (const [key, value] of Object.entries(properties)) {
    const type = allowed.get(key)
    if (type === undefined) return { ok: false, reason: 'unknown_property' }
    if (typeof value === 'string' && value.length > MAX_STRING_LENGTH) {
      return { ok: false, reason: 'string_too_long' }
    }
    if (!matchesType(type, value)) return { ok: false, reason: 'invalid_property' }
    props[key] = value
  }
  return {
    ok: true,
    event: {
      event,
      distinct_id: distinct_id.toLowerCase(),
      uuid: uuid.toLowerCase(),
      timestamp: new Date(ms).toISOString(),
      properties: props
    }
  }
}

export function parseBatch(body: string, now: number, catalog: Catalog = CATALOG): ParseResult {
  let raw: unknown
  try {
    raw = JSON.parse(body)
  } catch {
    return { ok: false, reason: 'invalid_json' }
  }
  if (!isRecord(raw) || Object.keys(raw).length !== 1 || !Array.isArray(raw.batch)) {
    return { ok: false, reason: 'invalid_shape' }
  }
  const batch: unknown[] = raw.batch
  if (batch.length === 0) return { ok: false, reason: 'empty_batch' }
  if (batch.length > MAX_EVENTS) return { ok: false, reason: 'batch_too_large' }
  const events: IngestEvent[] = []
  for (const [index, item] of batch.entries()) {
    const parsed = parseEvent(item, catalog, now)
    if (!parsed.ok) return { ok: false, reason: parsed.reason, index }
    events.push(parsed.event)
  }
  return { ok: true, events }
}
