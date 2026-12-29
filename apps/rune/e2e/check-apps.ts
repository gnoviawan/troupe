/**
 * Installs the two apps of the journey `check` on its server, Mail and Bank (`fake-office.ts`), the
 * way the app's own settings save an app. Nobody has them yet: the drive gives them to a teammate on
 * the page Apps, as a person does.
 *
 *   E2E_PORT=8291 bun apps/rune/e2e/check-apps.ts <dir>
 *
 * What the apps really send goes into `<dir>/mail.jsonl` and `<dir>/bank.jsonl`.
 */

import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { Ws } from './server-ws'

const REGISTRY = 'shared/lww/acp/mcp-servers'

const dir = process.argv[2]
if (!dir) throw new Error('usage: check-apps.ts <dir>')

const script = fileURLToPath(new URL('fake-office.ts', import.meta.url))
const installed = (id: string, name: string) => ({
  id,
  name,
  command: 'bun',
  args: [script, id, join(resolve(dir), `${id}.jsonl`)],
  env: [],
  enabled: true
})

const ws = await Ws.open(Number(process.env.E2E_PORT ?? 8291))
try {
  const current = await ws.request<{ revision?: number }>('store_read', { key: REGISTRY })
  await ws.request('store_write', {
    key: REGISTRY,
    value: { _version: 1, data: [installed('mail', 'Mail'), installed('bank', 'Bank')] },
    baseRevision: current.revision ?? 0
  })
  console.log('installed Mail and Bank')
} finally {
  ws.close()
}
