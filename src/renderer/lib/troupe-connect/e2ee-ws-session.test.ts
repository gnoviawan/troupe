import { afterEach, describe, expect, it } from 'vitest'
import {
  createE2eeRelayWebSocket,
  RELAY_BEARER_SUBPROTOCOL_PREFIX,
  RELAY_SUBPROTOCOL,
  relaySessionSubprotocols
} from './e2ee-ws'
import { writeStoredConnectSession } from './session-cache'

/**
 * #2844 review blocker 1(c): a relay channel of the signed-in owner presents
 * its Connect session so the edge admits it from the session budget, which an
 * anonymous pairing flood cannot exhaust.
 */
describe('relay channel session subprotocols', () => {
  afterEach(() => writeStoredConnectSession(null))

  it('offers the relay subprotocol plus the bearer only to the issuing Connect origin', () => {
    writeStoredConnectSession({
      connectUrl: 'https://connect.usetroupe.dev',
      sessionToken: 'tcs_abc-123'
    })
    expect(relaySessionSubprotocols('wss://connect.usetroupe.dev/v1/relay/h1/ws')).toEqual([
      RELAY_SUBPROTOCOL,
      `${RELAY_BEARER_SUBPROTOCOL_PREFIX}tcs_abc-123`
    ])
    expect(relaySessionSubprotocols('wss://evil.example/v1/relay/h1/ws')).toBeUndefined()
    expect(relaySessionSubprotocols('ws://connect.usetroupe.dev/v1/relay/h1/ws')).toBeUndefined()
  })

  it('offers nothing when signed out (pairing devices stay anonymous)', () => {
    expect(relaySessionSubprotocols('wss://connect.usetroupe.dev/v1/relay/h1/ws')).toBeUndefined()
  })

  it('opens the raw relay socket with the subprotocols', () => {
    writeStoredConnectSession({
      connectUrl: 'https://connect.usetroupe.dev',
      sessionToken: 'tcs_xyz'
    })
    const seen: Array<string[] | undefined> = []
    class FakeRawSocket {
      readyState = 0
      onopen = null
      onmessage = null
      onerror = null
      onclose = null
      constructor(_url: string, protocols?: string[]) {
        seen.push(protocols)
      }
      send() {}
      close() {}
    }
    createE2eeRelayWebSocket(
      'wss://connect.usetroupe.dev/v1/relay/h1/terminal/ws',
      'spki',
      FakeRawSocket as unknown as typeof WebSocket
    )
    writeStoredConnectSession(null)
    createE2eeRelayWebSocket(
      'wss://connect.usetroupe.dev/v1/relay/h1/ws',
      'spki',
      FakeRawSocket as unknown as typeof WebSocket
    )
    expect(seen).toEqual([
      [RELAY_SUBPROTOCOL, `${RELAY_BEARER_SUBPROTOCOL_PREFIX}tcs_xyz`],
      undefined
    ])
  })
})
