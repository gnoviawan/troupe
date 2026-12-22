import {
  type Catalog,
  type IngestEvent,
  MAX_BODY_BYTES,
  parseBatch,
  type RejectReason
} from './validate'

const POSTHOG_BATCH_URL = 'https://eu.i.posthog.com/batch/'

const LANDING_ORIGIN =
  /^https:\/\/(?:(?:www\.)?usetroupe\.dev|(?:[a-z0-9-]+\.)?termul-landing\.pages\.dev)$/

export interface RateLimiter {
  limit(options: { key: string }): Promise<{ success: boolean }>
}

export interface Deps {
  postHogKey: string | undefined
  catalog: Catalog
  installLimiter: RateLimiter
  ipLimiter: RateLimiter
  now: () => number
  fetch: (url: string, init: RequestInit) => Promise<Response>
  log: (entry: Record<string, unknown>) => void
}

type ErrorCode =
  | RejectReason
  | 'not_found'
  | 'method_not_allowed'
  | 'posthog_key_missing'
  | 'rate_limited'
  | 'upstream_error'

const ERROR_STATUS: Record<ErrorCode, number> = {
  body_too_large: 413,
  invalid_json: 400,
  invalid_shape: 400,
  empty_batch: 400,
  batch_too_large: 400,
  unknown_event: 400,
  unknown_property: 400,
  invalid_property: 400,
  string_too_long: 400,
  property_too_large: 400,
  timestamp_out_of_range: 400,
  not_found: 404,
  method_not_allowed: 405,
  posthog_key_missing: 503,
  rate_limited: 429,
  upstream_error: 502
}

const ERROR_HEADERS: Partial<Record<ErrorCode, Record<string, string>>> = {
  method_not_allowed: { Allow: 'POST, OPTIONS' },
  rate_limited: { 'Retry-After': '60' }
}

function corsHeaders(request: Request): Record<string, string> {
  const origin = request.headers.get('Origin')
  if (!origin || !LANDING_ORIGIN.test(origin)) return {}
  return {
    'Access-Control-Allow-Origin': origin,
    'Access-Control-Allow-Methods': 'POST, OPTIONS',
    'Access-Control-Allow-Headers': 'Content-Type',
    'Access-Control-Max-Age': '86400',
    Vary: 'Origin'
  }
}

function json(request: Request, status: number, body: unknown, extra: Record<string, string> = {}) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', ...corsHeaders(request), ...extra }
  })
}

function reject(request: Request, deps: Deps, code: ErrorCode, index?: number): Response {
  const status = ERROR_STATUS[code]
  const where = index === undefined ? {} : { index }
  deps.log({ msg: 'ingest_rejected', code, status, ...where })
  return json(request, status, { error: code, ...where }, ERROR_HEADERS[code] ?? {})
}

async function readCappedBody(request: Request): Promise<string | null> {
  if (Number(request.headers.get('Content-Length') ?? 0) > MAX_BODY_BYTES) return null
  if (!request.body) return ''
  const reader = request.body.getReader()
  const decoder = new TextDecoder()
  let text = ''
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) return text + decoder.decode()
    size += value.byteLength
    if (size > MAX_BODY_BYTES) {
      await reader.cancel()
      return null
    }
    text += decoder.decode(value, { stream: true })
  }
}

async function forward(
  events: IngestEvent[],
  apiKey: string,
  country: string | undefined,
  deps: Deps
): Promise<boolean> {
  const batch = events.map((event) => ({
    ...event,
    properties: {
      ...event.properties,
      ...(country ? { $geoip_country_code: country } : {}),
      $geoip_disable: true,
      $process_person_profile: false
    }
  }))
  let upstream: Response
  try {
    upstream = await deps.fetch(POSTHOG_BATCH_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ api_key: apiKey, batch })
    })
  } catch (error) {
    deps.log({ msg: 'upstream_unreachable', error: String(error) })
    return false
  }
  if (!upstream.ok) {
    deps.log({ msg: 'upstream_failed', upstream_status: upstream.status })
    return false
  }
  return true
}

const NOT_A_COUNTRY = new Set(['XX', 'T1'])

function realCountry(code: string | undefined): string | undefined {
  return code && !NOT_A_COUNTRY.has(code) ? code : undefined
}

function ipLimitKey(ip: string): string {
  if (!ip.includes(':') || ip.includes('.')) return ip
  const [head = '', tail] = ip.split('::')
  const left = head ? head.split(':') : []
  const right = tail ? tail.split(':') : []
  const zeros = tail === undefined ? [] : Array(8 - left.length - right.length).fill('0')
  const groups = [...left, ...zeros, ...right].slice(0, 4)
  return `${groups.map((g) => g.toLowerCase().replace(/^0+(?=.)/, '')).join(':')}::/64`
}

async function withinRateLimit(
  events: IngestEvent[],
  clientIp: string,
  deps: Deps
): Promise<boolean> {
  const outcomes = await Promise.all(
    events.flatMap((e) => [
      deps.installLimiter.limit({ key: e.distinct_id }),
      deps.ipLimiter.limit({ key: clientIp })
    ])
  )
  return outcomes.every((outcome) => outcome.success)
}

export async function handle(request: Request, deps: Deps): Promise<Response> {
  if (new URL(request.url).pathname !== '/batch') return reject(request, deps, 'not_found')
  if (request.method === 'OPTIONS') {
    return new Response(null, { status: 204, headers: corsHeaders(request) })
  }
  if (request.method !== 'POST') return reject(request, deps, 'method_not_allowed')
  if (!deps.postHogKey) return reject(request, deps, 'posthog_key_missing')

  const body = await readCappedBody(request)
  if (body === null) return reject(request, deps, 'body_too_large')
  const parsed = parseBatch(body, deps.now(), deps.catalog)
  if (!parsed.ok) return reject(request, deps, parsed.reason, parsed.index)
  const clientIp = ipLimitKey(request.headers.get('CF-Connecting-IP') ?? 'unknown')
  if (!(await withinRateLimit(parsed.events, clientIp, deps))) {
    return reject(request, deps, 'rate_limited')
  }

  const country = realCountry((request as { cf?: { country?: string } }).cf?.country)
  if (!(await forward(parsed.events, deps.postHogKey, country, deps))) {
    return reject(request, deps, 'upstream_error')
  }
  deps.log({ msg: 'ingest_forwarded', events: parsed.events.length })
  return json(request, 200, { status: 1 })
}
