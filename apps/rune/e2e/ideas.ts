/**
 * Gives a crew member ideas, as if one of its looks had left them. The fake agent may not look
 * around, and a real look takes a quarter of an hour, so this puts them in the isolated server's
 * store and changes the member's initiative, which makes the host send its view again.
 *
 *   E2E_PORT=8288 bun apps/rune/e2e/ideas.ts <member-id> <fixture-ready file>
 *
 * Prints `{"supported": false}` for a host without crew initiative, else the ideas' ids:
 * `{"supported": true, "start": "...", "away": "..."}`.
 */

import { Database } from 'bun:sqlite'
import { randomUUID } from 'node:crypto'
import { Ws } from './server-ws'

const DAY_MS = 86_400_000

type Settings = { memberId: string; revision: number }
type Member = { id: string; createdAt: number }

const [memberId, readyFile] = process.argv.slice(2)
if (!memberId || !readyFile) throw new Error('usage: ideas.ts <member-id> <fixture-ready file>')

const ws = await Ws.open(Number(process.env.E2E_PORT ?? 8288))
try {
  // An older host refuses a request type it does not know. A failure of its own is a failure.
  const view = await ws
    .request<{ members: Settings[] }>('crew_initiative', { memberId })
    .catch((error: Error) => {
      if (error.message.includes('CREW_')) throw error
      console.error(error.message)
      return null
    })
  if (view) console.log(JSON.stringify({ supported: true, ...(await seed(view.members)) }))
  else console.log(JSON.stringify({ supported: false }))
} finally {
  ws.close()
}

async function seed(settings: Settings[]) {
  const { members } = await ws.request<{ members: Member[] }>('crew_list', {})
  const member = members.find((m) => m.id === memberId)
  if (!member) throw new Error(`no member ${memberId}`)
  const { stateDir } = (await Bun.file(readyFile).json()) as { stateDir: string }
  const db = new Database(`${stateDir}/automations.sqlite`, { readwrite: true })
  db.exec('PRAGMA busy_timeout = 5000')
  const insert = db.prepare(
    `INSERT INTO crew_idea (id, member_id, hire, look_id, run_id, topic, title_hash, state,
       created_at, expires_at, answered_at, idea_json)
     VALUES (?, ?, ?, 'e2e', 'e2e', ?, ?, 'new', ?, ?, NULL, ?)`
  )
  const now = Date.now()
  const leave = (title: string, text: string, age: number) => {
    const id = randomUUID()
    const body = { title, text, why: 'He wrote twice this morning', source: 'Mail · list_messages' }
    insert.run(
      id,
      memberId,
      member.createdAt,
      title,
      id,
      now - age,
      now + DAY_MS,
      JSON.stringify(body)
    )
    return id
  }
  const start = leave('Answer Pak Budi', 'Draft a reply that says when his order arrives.', 0)
  const away = leave('Sort the inbox', 'Sort the inbox', 60_000)
  db.close()
  const baseRevision = settings.find((m) => m.memberId === memberId)?.revision ?? 0
  await ws.command('crew_initiative_set', { memberId, baseRevision, level: 'suggest' })
  return { start, away }
}
