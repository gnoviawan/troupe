import catalogJson from './catalog.json'

export type PropertyType =
  | 'string'
  | 'semver'
  | 'hex64'
  | 'slug'
  | 'integer'
  | 'number'
  | 'boolean'
  | 'exception_list'
  | 'debug_images'
  | readonly string[]
  | { readonly list: readonly string[] }
export type Catalog = ReadonlyMap<string, ReadonlyMap<string, PropertyType>>
/** A PostHog `$exception_list`, checked key by key against `EXCEPTION`. */
export type ExceptionList = readonly Readonly<Record<string, unknown>>[]
/** A PostHog `$debug_images`, checked key by key against `DEBUG_IMAGE`. */
export type DebugImages = readonly Readonly<Record<string, unknown>>[]
export type PropertyValue = string | number | boolean | ExceptionList | DebugImages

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
  | 'property_too_large'
  | 'timestamp_out_of_range'

export type ParseResult =
  | { ok: true; events: IngestEvent[] }
  | { ok: false; reason: RejectReason; index?: number }

export const MAX_BODY_BYTES = 256 * 1024
export const MAX_EVENTS = 50
export const MAX_STRING_LENGTH = 512
export const MAX_EXCEPTIONS = 4
export const MAX_FRAMES = 50
export const MAX_EXCEPTION_LIST_BYTES = 64 * 1024
const MAX_EVENT_AGE_MS = 30 * 24 * 60 * 60 * 1000
const MAX_EVENT_LEAD_MS = 24 * 60 * 60 * 1000

const NAMED_TYPES = new Set([
  'string',
  'semver',
  'hex64',
  'slug',
  'integer',
  'number',
  'boolean',
  'exception_list',
  'debug_images'
])
const EVENT_FIELDS = new Set(['event', 'distinct_id', 'uuid', 'timestamp', 'properties'])
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
const HEX64 = /^[0-9a-f]{64}$/
/** Sent by Troupe Connect and keyed by the account's owner hash; every other event has a UUID. */
export const OWNER_KEYED_EVENTS: ReadonlySet<string> = new Set([
  'connect_signed_up',
  'connect_host_linked',
  'connect_relay_session_started'
])
const SLUG = /^[a-z0-9_-]{1,40}$/
const SEMVER = /^\d{1,5}\.\d{1,5}\.\d{1,8}(?:-(?:alpha|beta|rc|nightly|dev)(?:\.\d{1,8})?)?$/
const ISO_TIMESTAMP =
  /^(\d{4})-(\d{2})-(\d{2})T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2})$/

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isChoiceList(raw: unknown): raw is string[] {
  return Array.isArray(raw) && raw.length > 0 && raw.every((v) => typeof v === 'string')
}

function parsePropertyType(raw: unknown, where: string): PropertyType {
  if (typeof raw === 'string' && NAMED_TYPES.has(raw)) return raw as PropertyType
  if (isChoiceList(raw)) return raw
  if (isRecord(raw) && Object.keys(raw).length === 1 && isChoiceList(raw.list)) {
    return { list: raw.list }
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

function matchesType(
  type: Exclude<PropertyType, 'exception_list' | 'debug_images'>,
  value: unknown
): value is PropertyValue {
  if (typeof type === 'object' && 'list' in type) {
    return (
      typeof value === 'string' &&
      (value === '' || value.split(',').every((item) => type.list.includes(item)))
    )
  }
  if (typeof type !== 'string') return typeof value === 'string' && type.includes(value)
  switch (type) {
    case 'string':
      return typeof value === 'string'
    case 'semver':
      return typeof value === 'string' && SEMVER.test(value)
    case 'hex64':
      return typeof value === 'string' && HEX64.test(value)
    case 'slug':
      return typeof value === 'string' && SLUG.test(value)
    case 'boolean':
      return typeof value === 'boolean'
    case 'integer':
      return Number.isSafeInteger(value)
    case 'number':
      return typeof value === 'number' && Number.isFinite(value)
  }
}

type FieldType =
  | 'string'
  | 'boolean'
  | 'position'
  | RegExp
  | readonly string[]
  | { readonly fields: Shape }
  | { readonly listOf: Shape; readonly max: number }
type Shape = Readonly<Record<string, { readonly type: FieldType; readonly required: boolean }>>

const HEX_ADDRESS = /^0x[0-9a-f]{1,16}$/
/** ELF ids are lower case and Mach-O ids upper case, and PostHog compares them by case. */
const DEBUG_ID =
  /^(?:[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|[0-9A-F]{8}(?:-[0-9A-F]{4}){3}-[0-9A-F]{12})$/
const CHUNK_ID = /^assets\/[A-Za-z0-9_.-]{1,200}\.js$/

const FRAME: Shape = {
  platform: { type: ['custom', 'native', 'web:javascript'], required: true },
  lang: { type: ['rust', 'javascript'], required: true },
  function: { type: 'string', required: true },
  filename: { type: 'string', required: false },
  lineno: { type: 'position', required: false },
  colno: { type: 'position', required: false },
  resolved: { type: 'boolean', required: false },
  in_app: { type: 'boolean', required: false },
  instruction_addr: { type: HEX_ADDRESS, required: false },
  chunk_id: { type: CHUNK_ID, required: false }
}

const EXCEPTION: Shape = {
  type: { type: 'string', required: true },
  value: { type: 'string', required: true },
  mechanism: {
    type: {
      fields: {
        handled: { type: 'boolean', required: false },
        synthetic: { type: 'boolean', required: false }
      }
    },
    required: false
  },
  stacktrace: {
    type: {
      fields: {
        type: { type: ['raw'], required: true },
        frames: { type: { listOf: FRAME, max: MAX_FRAMES }, required: true }
      }
    },
    required: false
  }
}

const EXCEPTION_LIST: FieldType = { listOf: EXCEPTION, max: MAX_EXCEPTIONS }

/** Only the program that crashed. No key can hold a path or name another library. */
const DEBUG_IMAGE: Shape = {
  debug_id: { type: DEBUG_ID, required: true },
  image_addr: { type: HEX_ADDRESS, required: true },
  image_size: { type: 'position', required: true }
}

const DEBUG_IMAGES: FieldType = { listOf: DEBUG_IMAGE, max: 1 }

function isEnum(type: FieldType): type is readonly string[] {
  return Array.isArray(type)
}

function checkField(type: FieldType, value: unknown): RejectReason | null {
  if (type === 'string') {
    if (typeof value !== 'string') return 'invalid_property'
    return value.length > MAX_STRING_LENGTH ? 'string_too_long' : null
  }
  if (type === 'boolean') return typeof value === 'boolean' ? null : 'invalid_property'
  if (type === 'position') {
    return Number.isSafeInteger(value) && (value as number) >= 0 ? null : 'invalid_property'
  }
  if (type instanceof RegExp) {
    return typeof value === 'string' && type.test(value) ? null : 'invalid_property'
  }
  if (isEnum(type)) {
    return typeof value === 'string' && type.includes(value) ? null : 'invalid_property'
  }
  if ('listOf' in type) {
    if (!Array.isArray(value) || value.length === 0 || value.length > type.max) {
      return 'invalid_property'
    }
    for (const item of value) {
      const reason = checkField({ fields: type.listOf }, item)
      if (reason) return reason
    }
    return null
  }
  if (!isRecord(value)) return 'invalid_property'
  if (Object.keys(value).some((key) => !Object.hasOwn(type.fields, key))) return 'invalid_property'
  for (const [key, field] of Object.entries(type.fields)) {
    if (value[key] === undefined) {
      if (field.required) return 'invalid_property'
      continue
    }
    const reason = checkField(field.type, value[key])
    if (reason) return reason
  }
  return null
}

function checkExceptionList(value: unknown): RejectReason | null {
  const reason = checkField(EXCEPTION_LIST, value)
  if (reason) return reason
  const bytes = new TextEncoder().encode(JSON.stringify(value)).length
  return bytes > MAX_EXCEPTION_LIST_BYTES ? 'property_too_large' : null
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
  const idShape = OWNER_KEYED_EVENTS.has(event) ? HEX64 : UUID
  if (typeof distinct_id !== 'string' || !idShape.test(distinct_id)) {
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
    if (type === 'exception_list') {
      const reason = checkExceptionList(value)
      if (reason) return { ok: false, reason }
      props[key] = value as ExceptionList
      continue
    }
    if (type === 'debug_images') {
      const reason = checkField(DEBUG_IMAGES, value)
      if (reason) return { ok: false, reason }
      props[key] = value as DebugImages
      continue
    }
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
