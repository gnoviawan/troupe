/** Types and loader for `fixture.json`, the one world both captures draw. */

import { readFileSync } from 'node:fs'
import { join } from 'node:path'

export interface FixtureEvent {
  seq: number
  type: string
  payload: Record<string, unknown>
}

export interface Fixture {
  now: number
  viewport: { width: number; height: number }
  account: { login: string }
  hosts: {
    id: string
    name: string
    online: boolean
    route: 'relay' | 'custom'
    lastSeenAgoMs: number
  }[]
  activeHostId: string
  projects: { id: string; name: string; color: string; path: string }[]
  activeProjectId: string
  agents: { id: string; configId: string; name: string; command?: string; status: string }[]
  runtimeAgent: { id: string; configId: string; name: string }
  chats: {
    id: string
    projectId: string | null
    title: string
    ageMs: number
    busy: boolean
    unread: boolean
  }[]
  transcripts: Record<string, FixtureEvent[]>
}

export const FIXTURE_PATH = join(import.meta.dir, 'fixture.json')

export function loadFixture(path = FIXTURE_PATH): Fixture {
  return JSON.parse(readFileSync(path, 'utf8')) as Fixture
}
