// Writes the vectors Rune's `oauth_redirect_returns_to` is checked against (#3012, P1.3l).
//
// Every combination of the URL parts below, run through the Connect worker's own
// `isAllowedOAuthRedirect` (infra/connect/src/oauth.ts). Rerun after changing either side:
//   bun scripts/quality/oauth-redirect-vectors.ts
import { writeFileSync } from 'node:fs'
import { isAllowedOAuthRedirect } from '../../infra/connect/src/oauth'

const schemes = ['https', 'http', 'HTTPS', 'ftp', 'javascript']
const userinfo = ['', 'me@', 'me:pw@']
const hosts = [
  'app.usetroupe.dev',
  'APP.usetroupe.dev',
  'app.usetroupe.dev.evil.example',
  'evil.app.usetroupe.dev',
  'troupe.example.com',
  'localhost',
  'LOCALHOST',
  '127.0.0.1',
  '[::1]',
  'localhost.evil.example'
]
const ports = ['', ':443', ':8443', ':5173']
const paths = [
  '',
  '/',
  '/app',
  '/app/',
  '/app/chat',
  '/application',
  '//evil.example',
  '/a\\b',
  '/chat?x=1#y'
]
const apps = [
  'https://app.usetroupe.dev',
  'https://app.usetroupe.dev/app/',
  'http://localhost:5173',
  '',
  'not a url'
]

// The file holds the part lists and the allowed combinations only: the Rust test builds every
// combination from the lists and checks it is allowed exactly when it is listed.
const allowed: [string, string, boolean][] = []
let total = 0
for (const app of apps) {
  for (const dev of [false, true]) {
    for (const scheme of schemes) {
      for (const user of userinfo) {
        for (const host of hosts) {
          for (const port of ports) {
            for (const path of paths) {
              const page = `${scheme}://${user}${host}${port}${path}`
              total += 1
              if (isAllowedOAuthRedirect(page, app, dev)) allowed.push([page, app, dev])
            }
          }
        }
      }
    }
  }
}
const out = 'apps/rune/crates/app/src/settings_troupe_connect_oauth_route_vectors.json'
writeFileSync(
  out,
  `${JSON.stringify({ schemes, userinfo, hosts, ports, paths, apps, total, allowed }, null, 0)}\n`
)
console.log(`${total} combinations, ${allowed.length} allowed, written to ${out}`)
