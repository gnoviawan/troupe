import { describe, expect, it } from 'vitest'
import {
  type RemoteAccessStatusInput,
  remoteAccessStatus,
  remoteAccessStatusLamp,
  remoteAccessStatusWord
} from './status'
import vectors from './status-vectors.json'

const base: RemoteAccessStatusInput = {
  isThisComputer: true,
  adminOff: false,
  linked: false,
  online: false,
  directRoute: false,
  needsYou: false,
  linkLost: false
}

describe('remoteAccessStatus vectors (shared with Rune remote_access_status)', () => {
  it('covers every input combination', () => {
    expect(vectors.cases).toHaveLength(128)
  })

  for (const v of vectors.cases) {
    it(`${JSON.stringify(v.input)} -> ${v.status}`, () => {
      const status = remoteAccessStatus(v.input)
      expect(status).toBe(v.status as ReturnType<typeof remoteAccessStatus>)
      expect(remoteAccessStatusWord(status)).toBe(v.word)
      expect(remoteAccessStatusLamp(status)).toBe(
        v.lamp as ReturnType<typeof remoteAccessStatusLamp>
      )
    })
  }
})

describe('remoteAccessStatus rules (spec 5.2)', () => {
  it('this computer, not linked and no direct route, is Not set up', () => {
    expect(remoteAccessStatusWord(remoteAccessStatus(base))).toBe('Not set up')
  })
  it('linked but relay not up is Connecting, never Offline, for this computer', () => {
    expect(remoteAccessStatus({ ...base, linked: true })).toBe('connecting')
  })
  it('another computer that is not reachable is Offline', () => {
    expect(remoteAccessStatus({ ...base, isThisComputer: false, linked: true })).toBe('offline')
  })
  it('the route never appears in the word', () => {
    const word = remoteAccessStatusWord(remoteAccessStatus({ ...base, linked: true, online: true }))
    expect(word).toBe('Online')
  })
  it('administrator off wins over everything', () => {
    expect(remoteAccessStatus({ ...base, adminOff: true, online: true, needsYou: true })).toBe(
      'off'
    )
  })
  it('a link Connect forgot is Link lost, never Connecting', () => {
    const status = remoteAccessStatus({ ...base, linked: true, linkLost: true })
    expect(status).toBe('link_lost')
    expect(remoteAccessStatusWord(status)).toBe('Link lost')
    expect(remoteAccessStatusLamp(status)).toBe('warning')
  })
  it('link lost wins over needs you, administrator off wins over link lost', () => {
    expect(remoteAccessStatus({ ...base, linked: true, linkLost: true, needsYou: true })).toBe(
      'link_lost'
    )
    expect(remoteAccessStatus({ ...base, adminOff: true, linkLost: true })).toBe('off')
  })
  it('needs you wins over online', () => {
    expect(remoteAccessStatus({ ...base, online: true, needsYou: true })).toBe('needs_you')
  })
})
