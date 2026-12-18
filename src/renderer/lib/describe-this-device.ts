/**
 * The name a client gives itself when it enrolls with a host (build contract,
 * data shape 4): "Chrome on Windows", "Safari on iPhone", "Troupe on Mac".
 * `userAgentOrPlatform` is a browser user agent, or a platform word such as
 * `windows`; `app` names a desktop app, which wins over the browser it embeds.
 * The Rune twin is `model::this_device::describe_this_device`; both replay
 * `src/shared/remote-access/this-device-vectors.json`.
 */

const OS: ReadonlyArray<[RegExp, string]> = [
  [/iphone|ipod/, 'iPhone'],
  [/ipad/, 'iPad'],
  [/android/, 'Android'],
  [/cros/, 'ChromeOS'],
  [/windows|win32|win64/, 'Windows'],
  [/mac os|macintosh|macos|darwin/, 'Mac'],
  [/linux|x11/, 'Linux'],
  [/^ios$/, 'iPhone']
]

const BROWSER: ReadonlyArray<[RegExp, string]> = [
  [/edg\/|edga\/|edgios\//, 'Edge'],
  [/opr\/|opera/, 'Opera'],
  [/samsungbrowser\//, 'Samsung Internet'],
  [/firefox\/|fxios\//, 'Firefox'],
  [/crios\/|chrome\/|chromium\//, 'Chrome'],
  [/safari\//, 'Safari']
]

const first = (table: ReadonlyArray<[RegExp, string]>, text: string): string | null =>
  table.find(([pattern]) => pattern.test(text))?.[1] ?? null

export function describeThisDevice(userAgentOrPlatform: string, app: string | null = null): string {
  const text = userAgentOrPlatform.trim().toLowerCase()
  const os = first(OS, text)
  const name = app ?? first(BROWSER, text)
  if (name && os) return `${name} on ${os}`
  if (name) return name
  return os ? `Browser on ${os}` : 'Browser'
}
