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
import {
  __resetRelayPairingForTesting,
  ensureRelayPairingHost,
  NO_RELAY_ROUTE_DETAIL,
  NO_RELAY_ROUTE_TITLE
} from './relay-pairing'
import { __resetSavedHostsForTesting, createSavedHostStore, savedHostsStore } from './saved-hosts'
import { writeStoredConnectSession } from './troupe-connect/session-cache'

const toastError = vi.hoisted(() => vi.fn())
vi.mock('sonner', () => ({ toast: { error: toastError } }))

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
  toastError.mockClear()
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
    // The link is a dead end for this host, and says so (#2844 review).
    expect(toastError).toHaveBeenCalledWith(
      NO_RELAY_ROUTE_TITLE,
      expect.objectContaining({ description: NO_RELAY_ROUTE_DETAIL })
    )
  })

  it('selects a saved host that has a relay route without a dead-end message', async () => {
    const store = savedHostsStore()
    await store.upsertHost(
      { id: 'host-relay', displayName: 'Studio', publicSpki: SPKI, generation: 1 },
      []
    )
    await store.addManualRoute('host-relay', 'https://connect.usetroupe.dev', 'relay')
    _setInitialDevicePairingForTesting(relayLink)
    await ensureRelayPairingHost('host-relay')
    expect(toastError).not.toHaveBeenCalled()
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
    expect(toastError).not.toHaveBeenCalled()
    expect(saved?.routes).toEqual([
      expect.objectContaining({
        url: 'https://connect.usetroupe.dev',
        kind: 'relay',
        source: 'manual'
      })
    ])
  })

  it('retries a failed save on the next lookup instead of caching it (#2844 review)', async () => {
    _setInitialDevicePairingForTesting(relayLink)
    const store = savedHostsStore()
    const create = vi
      .spyOn(store, 'createHostWithManualRoute')
      .mockRejectedValueOnce(new Error('QuotaExceededError'))
    await ensureRelayPairingHost('host-relay')
    expect(await store.getHost('host-relay')).toBeNull()

    await ensureRelayPairingHost('host-relay')
    expect(create).toHaveBeenCalledTimes(2)
    expect((await store.getHost('host-relay'))?.routes).toHaveLength(1)

    // A completed save stays deduplicated.
    await ensureRelayPairingHost('host-relay')
    expect(create).toHaveBeenCalledTimes(2)
    create.mockRestore()
  })

  it('writes the new host and its relay route in one storage write (#2844 review)', async () => {
    const puts: unknown[] = []
    const backend = {
      rows: new Map<string, unknown>(),
      async getAll() {
        return [...this.rows.values()]
      },
      async put(host: { id: string }) {
        puts.push(structuredClone(host))
        this.rows.set(host.id, host)
      },
      async delete(id: string) {
        this.rows.delete(id)
      },
      async clear() {
        this.rows.clear()
      }
    }
    const store = createSavedHostStore(backend as never)
    const created = await store.createHostWithManualRoute(
      { id: 'host-relay', displayName: 'Troupe computer', publicSpki: SPKI, generation: 1 },
      'https://connect.usetroupe.dev',
      'relay'
    )
    expect(created?.created).toBe(true)
    expect(puts).toHaveLength(1)
    expect(puts[0]).toMatchObject({
      routes: [expect.objectContaining({ kind: 'relay', source: 'manual' })]
    })

    // An existing host is returned untouched, with no write.
    const again = await store.createHostWithManualRoute(
      { id: 'host-relay', displayName: 'Other', publicSpki: SPKI, generation: 1 },
      'https://evil.example',
      'relay'
    )
    expect(again?.created).toBe(false)
    expect(again?.host.displayName).toBe('Troupe computer')
    expect(puts).toHaveLength(1)
  })

  it('creates a host once when two tabs open the link together (#2844 review)', async () => {
    // One backend shared by two stores, each with its own mutation queue, as
    // two tabs share one IndexedDB database.
    const rows = new Map<string, unknown>()
    const backend = {
      async getAll() {
        return [...rows.values()]
      },
      async put(host: { id: string }) {
        rows.set(host.id, structuredClone(host))
      },
      async insertIfAbsent(host: { id: string }) {
        const existing = rows.get(host.id)
        if (existing) return structuredClone(existing)
        rows.set(host.id, structuredClone(host))
        return null
      },
      async delete(id: string) {
        rows.delete(id)
      },
      async clear() {
        rows.clear()
      }
    }
    const tabA = createSavedHostStore(backend as never)
    const tabB = createSavedHostStore(backend as never)
    const identity = { id: 'host-relay', publicSpki: SPKI, generation: 1 }
    const [a, b] = await Promise.all([
      tabA.createHostWithManualRoute(
        { ...identity, displayName: 'Tab A' },
        'https://connect.usetroupe.dev',
        'relay'
      ),
      tabB.createHostWithManualRoute(
        { ...identity, displayName: 'Tab B' },
        'https://connect.usetroupe.dev',
        'relay'
      )
    ])
    expect([a?.created, b?.created].filter(Boolean)).toHaveLength(1)
    const winner = a?.created ? 'Tab A' : 'Tab B'
    expect(a?.host.displayName).toBe(winner)
    expect(b?.host.displayName).toBe(winner)
    expect((rows.get('host-relay') as { displayName: string }).displayName).toBe(winner)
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
