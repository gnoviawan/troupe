import { webcrypto } from 'node:crypto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { PairingFragment } from './device-credential'
import {
  _setInitialDevicePairingForTesting,
  relayPairingTarget,
  selectRelayPairingHost
} from './device-pairing'
import {
  __resetHostAuthenticationForTesting,
  getActiveHostId,
  setActiveHostId
} from './host-context'
import { __resetRelayPairingForTesting, ensureRelayPairingHost } from './relay-pairing'
import { __resetSavedHostsForTesting, savedHostsStore } from './saved-hosts'
import { writeStoredConnectSession } from './troupe-connect/session-cache'

const hosted = vi.hoisted(() => ({ value: true }))
vi.mock('./troupe-connect/hosted-mode', () => ({
  isHostedWebClient: () => hosted.value,
  isHostedFleetLobbyActive: () => false
}))

// The Rust `pairing_url` fixture: this SPKI's fingerprint is `XNJS-wzokyQ2-vjM0QQJgQ`.
const SPKI =
  'MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q'
const relayLink: PairingFragment = {
  code: 'relay-code',
  hostId: 'host-relay',
  fingerprint: 'XNJS-wzokyQ2-vjM0QQJgQ',
  spki: SPKI,
  relay: 'https://connect.usetroupe.dev'
}

beforeEach(() => {
  vi.stubGlobal('crypto', webcrypto)
  hosted.value = true
  __resetSavedHostsForTesting()
  __resetRelayPairingForTesting()
  __resetHostAuthenticationForTesting()
  setActiveHostId('local')
})

afterEach(() => {
  _setInitialDevicePairingForTesting(null)
  writeStoredConnectSession(null)
})

describe('relay pairing links (#2840 H3)', () => {
  it('reads the relay target only from a link that carries the key and an HTTPS relay', () => {
    expect(relayPairingTarget(relayLink)).toEqual({
      hostId: 'host-relay',
      publicSpki: SPKI,
      relayUrl: 'https://connect.usetroupe.dev'
    })
    const direct: PairingFragment = { code: 'c', hostId: 'h', fingerprint: 'f' }
    expect(relayPairingTarget(direct)).toBeNull()
    expect(relayPairingTarget({ ...relayLink, relay: 'http://connect.evil.example' })).toBeNull()
    expect(relayPairingTarget({ ...relayLink, relay: 'not a url' })).toBeNull()
    // A loopback dev Connect server is only trusted as the signed-in session's issuer.
    expect(relayPairingTarget({ ...relayLink, relay: 'http://localhost:8787' })).toBeNull()
    writeStoredConnectSession({ connectUrl: 'http://localhost:8787', sessionToken: 'tcs_dev' })
    expect(relayPairingTarget({ ...relayLink, relay: 'http://localhost:8787' })?.relayUrl).toBe(
      'http://localhost:8787'
    )
  })

  it("refuses a relay that is not this app's Connect server or the session issuer (#2844 review)", async () => {
    const evil: PairingFragment = { ...relayLink, relay: 'https://evil.example' }
    expect(relayPairingTarget(evil)).toBeNull()
    expect(selectRelayPairingHost(evil)).toBeNull()
    expect(getActiveHostId()).toBe('local')
    _setInitialDevicePairingForTesting(evil)
    await ensureRelayPairingHost('host-relay')
    expect(await savedHostsStore().listHosts()).toEqual([])
  })

  it('never adds or changes routes on an already saved host; it is only selected (#2844 review)', async () => {
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-relay', displayName: 'Studio', publicSpki: SPKI, generation: 1 },
      [{ url: 'https://studio.lan:7681', kind: 'lan' } as never]
    )
    const before = await store.getHost('host-relay')

    // Even a link on the trusted Connect origin leaves the saved host as it was.
    _setInitialDevicePairingForTesting(relayLink)
    expect(selectRelayPairingHost(relayLink)).toBe('host-relay')
    await ensureRelayPairingHost('host-relay')
    const after = await store.getHost('host-relay')
    expect(after?.routes).toEqual(before?.routes)
    expect(after?.routes.some((r) => r.kind === 'relay')).toBe(false)
    expect(after?.displayName).toBe('Studio')
  })

  it('selects the link host on the hosted web app only', () => {
    hosted.value = false
    expect(selectRelayPairingHost(relayLink)).toBeNull()
    expect(getActiveHostId()).toBe('local')

    hosted.value = true
    expect(selectRelayPairingHost(relayLink)).toBe('host-relay')
    expect(getActiveHostId()).toBe('host-relay')
  })

  it('saves the host with its pinned key and a manual relay route before the transport reads it', async () => {
    _setInitialDevicePairingForTesting(relayLink)
    await ensureRelayPairingHost('host-relay')
    const saved = await savedHostsStore().getHost('host-relay')
    expect(saved?.publicSpki).toBe(SPKI)
    expect(saved?.routes).toEqual([
      expect.objectContaining({
        url: 'https://connect.usetroupe.dev',
        kind: 'relay',
        source: 'manual'
      })
    ])
  })

  it('does not save a key that fails the link fingerprint', async () => {
    _setInitialDevicePairingForTesting({ ...relayLink, fingerprint: 'AAAAAAAAAAAAAAAAAAAAAA' })
    await ensureRelayPairingHost('host-relay')
    expect(await savedHostsStore().getHost('host-relay')).toBeNull()
  })

  it('leaves other hosts and direct links alone', async () => {
    _setInitialDevicePairingForTesting(relayLink)
    await ensureRelayPairingHost('another-host')
    expect(await savedHostsStore().listHosts()).toEqual([])

    _setInitialDevicePairingForTesting({ code: 'c', hostId: 'host-relay', fingerprint: 'f' })
    await ensureRelayPairingHost('host-relay')
    expect(await savedHostsStore().listHosts()).toEqual([])
  })
})
