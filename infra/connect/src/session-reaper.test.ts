import { Database } from 'bun:sqlite'
import { describe, expect, it } from 'bun:test'
import { SqliteConnectStore } from './store'
import workerEntry, { ControlPlaneRoom, type WorkerEnv } from './worker'

describe('expired sessions', () => {
  it('the scheduled reaper deletes expired sessions and keeps live ones', async () => {
    const db = new Database(':memory:')
    const namespace = {
      idFromName: (name: string) => name,
      get: () => ({ fetch: async () => new Response() })
    }
    const env = {
      TOKEN_ENCRYPTION_SECRET: 'worker_secret_key_material',
      CONTROL_PLANE: namespace,
      RELAY_ROOMS: namespace
    } satisfies WorkerEnv
    const room = new ControlPlaneRoom(
      {
        id: { toString: () => 'global' },
        storage: {
          sql: {
            exec: (q: string, ...bindings: unknown[]) => {
              const stmt = db.query(q)
              const upper = q.trimStart().toUpperCase()
              if (upper.startsWith('SELECT') || upper.startsWith('PRAGMA')) {
                const rows = stmt.all(...(bindings as never[])) as Record<string, unknown>[]
                return { toArray: () => rows }
              }
              const res = stmt.run(...(bindings as never[]))
              return { rowsWritten: res.changes, toArray: () => [] }
            }
          },
          transactionSync: <T>(fn: () => T) =>
            db.inTransaction ? db.transaction(fn)() : db.transaction(fn).immediate()
        }
      },
      env
    )
    const insert = db.query(
      'INSERT INTO sessions (session_id, github_user_id, expires_at_ms, created_at_ms) VALUES (?, 1, ?, 0)'
    )
    insert.run('expired', Date.now() - 60_000)
    insert.run('live', Date.now() + 3_600_000)

    await workerEntry.scheduled(null, {
      ...env,
      CONTROL_PLANE: { ...namespace, get: () => ({ fetch: (req: Request) => room.fetch(req) }) }
    } as WorkerEnv)

    expect(db.query('SELECT session_id FROM sessions').all()).toEqual([{ session_id: 'live' }])
    db.close()
  })

  it('a session lives through its last millisecond', () => {
    const store = new SqliteConnectStore()
    store.upsertUser({ githubUserId: 1, githubLogin: 'ada', nowMs: 0, defaultMaxHosts: 3 })
    store.createSession('s1', 1, 0, 1000)
    store.deleteExpiredSessions(1000)
    expect(store.getUserBySession('s1', 1000)?.githubLogin).toBe('ada')
    store.deleteExpiredSessions(1001)
    expect(store.db.query('SELECT session_id FROM sessions').all()).toEqual([])
    store.close()
  })
})
