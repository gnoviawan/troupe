import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { describe, expect, it, vi } from 'vitest'

const SW_PATH = resolve(__dirname, '../../../public/sw.js')
const SW_SOURCE = readFileSync(SW_PATH, 'utf8')
const ORIGIN = 'https://troupe.example'

type SwHandler = (event: Record<string, unknown>) => void

interface FakeClient {
  url: string
  focused?: boolean
  visibilityState?: string
  focus: ReturnType<typeof vi.fn>
  postMessage: ReturnType<typeof vi.fn>
  navigate: ReturnType<typeof vi.fn>
}

function loadPushWorker(windowClients: FakeClient[] = [], preferredClient?: 'rune' | 'react') {
  const handlers = new Map<string, SwHandler[]>()
  const showNotification = vi.fn(async () => undefined)
  const matchAll = vi.fn(async () => windowClients)
  const openWindow = vi.fn(async () => null)
  const fetchMock = vi.fn(async () => ({ ok: true, status: 200 }))
  const cacheStub = {
    match: vi.fn(async (key: string) =>
      key === '/__troupe_preferred_client' && preferredClient ? new Response(preferredClient) : null
    ),
    put: vi.fn(async () => undefined),
    keys: vi.fn(async () => []),
    delete: vi.fn(async () => true),
    add: vi.fn(async () => undefined),
    addAll: vi.fn(async () => undefined)
  }

  const selfStub = {
    addEventListener: (type: string, handler: SwHandler) => {
      const list = handlers.get(type) ?? []
      list.push(handler)
      handlers.set(type, list)
    },
    location: { origin: ORIGIN },
    registration: { showNotification },
    clients: {
      claim: vi.fn(async () => undefined),
      matchAll,
      openWindow
    },
    skipWaiting: vi.fn()
  }

  runInNewContext(SW_SOURCE, {
    self: selfStub,
    caches: {
      open: vi.fn(async () => cacheStub),
      keys: vi.fn(async () => []),
      delete: vi.fn(async () => true)
    },
    fetch: fetchMock,
    URL,
    Response,
    Promise,
    AbortSignal,
    MessageChannel,
    setTimeout,
    clearTimeout
  })

  const firePush = async (rawPayload: unknown) => {
    const waits: Promise<unknown>[] = []
    const event = {
      data:
        rawPayload === undefined
          ? undefined
          : {
              json: () => {
                if (typeof rawPayload === 'string') return JSON.parse(rawPayload)
                return rawPayload
              },
              text: () => (typeof rawPayload === 'string' ? rawPayload : JSON.stringify(rawPayload))
            },
      waitUntil: (p: Promise<unknown>) => {
        waits.push(p)
      }
    }
    for (const handler of handlers.get('push') ?? []) {
      handler(event)
    }
    await Promise.all(waits)
  }

  const fireNotificationClick = async (data: unknown, action = '') => {
    const waits: Promise<unknown>[] = []
    const close = vi.fn()
    const event = {
      action,
      notification: { data, close },
      waitUntil: (p: Promise<unknown>) => {
        waits.push(p)
      }
    }
    for (const handler of handlers.get('notificationclick') ?? []) {
      handler(event)
    }
    await Promise.all(waits)
    return { close }
  }

  return { showNotification, matchAll, openWindow, fetchMock, firePush, fireNotificationClick }
}

function makeClient(url: string, extra: Partial<FakeClient> = {}): FakeClient {
  return {
    url,
    focused: false,
    visibilityState: 'hidden',
    focus: vi.fn(async () => undefined),
    postMessage: vi.fn(),
    navigate: vi.fn(async () => null),
    ...extra
  }
}

describe('public/sw.js Web Push handlers', () => {
  it('rejects push payloads with v !== 1 or non-string ids without showing a notification', async () => {
    const worker = loadPushWorker()

    await worker.firePush({
      v: 2,
      eventId: 'evt-1',
      hostId: 'host-1',
      chatId: 'chat-1',
      title: 'Troupe',
      body: 'An agent needs you'
    })
    await worker.firePush({
      v: 1,
      eventId: 123,
      hostId: 'host-1',
      chatId: 'chat-1',
      title: 'Troupe',
      body: 'An agent needs you'
    })
    await worker.firePush({
      v: 1,
      eventId: 'evt-2',
      hostId: null,
      chatId: 'chat-1',
      title: 'Troupe',
      body: 'An agent needs you'
    })
    await worker.firePush({
      v: 1,
      eventId: 'evt-3',
      hostId: 'host-1',
      chatId: 99,
      title: 'Troupe',
      body: 'An agent needs you'
    })
    await worker.firePush({
      v: 1,
      eventId: '',
      hostId: 'host-1',
      title: 'Troupe',
      body: 'An agent needs you'
    })
    await worker.firePush('{not-json')
    await worker.firePush(undefined)

    expect(worker.showNotification).not.toHaveBeenCalled()
  })

  it('ignores payload.url and builds a same-origin relative deep link from encoded ids', async () => {
    const worker = loadPushWorker()

    await worker.firePush({
      v: 1,
      eventId: 'req-42',
      hostId: 'host/1&a',
      chatId: 'chat 7?x',
      kind: 'permission-needed',
      url: 'https://evil.example/x',
      title: 'Troupe',
      body: 'An agent needs you'
    })

    expect(worker.showNotification).toHaveBeenCalledTimes(1)
    expect(worker.showNotification).toHaveBeenCalledWith('Troupe', {
      body: 'An agent needs you',
      tag: 'req-42',
      data: {
        hostId: 'host/1&a',
        chatId: 'chat 7?x',
        url: '/?host=host%2F1%26a&chat=chat%207%3Fx'
      }
    })
  })

  it('builds a host-only relative deep link when chatId is omitted (device-paired)', async () => {
    const worker = loadPushWorker()

    await worker.firePush({
      v: 1,
      eventId: 'pair-9',
      hostId: 'host-main',
      kind: 'device-paired',
      url: 'https://evil.example/phish',
      title: 'Troupe',
      body: 'New device paired'
    })

    expect(worker.showNotification).toHaveBeenCalledTimes(1)
    expect(worker.showNotification).toHaveBeenCalledWith('Troupe', {
      body: 'New device paired',
      tag: 'pair-9',
      data: {
        hostId: 'host-main',
        chatId: null,
        url: '/?host=host-main'
      }
    })
  })

  it('broadcasts push-received eventId only to same-origin window clients for dedupe', async () => {
    const sameOriginClient = makeClient(`${ORIGIN}/#/c/chat-1`)
    const foreignClient = makeClient('https://other.example/')
    const worker = loadPushWorker([foreignClient, sameOriginClient])

    await worker.firePush({
      v: 1,
      eventId: 'turn-77',
      hostId: 'host-1',
      chatId: 'chat-1',
      kind: 'turn-finished',
      title: 'Troupe',
      body: 'An agent finished'
    })

    expect(sameOriginClient.postMessage).toHaveBeenCalledWith({
      type: 'troupe:push-received',
      eventId: 'turn-77'
    })
    expect(foreignClient.postMessage).not.toHaveBeenCalled()
  })

  it('notificationclick closes the notification and focuses an existing same-origin client that acknowledges postMessage instead of navigating or opening a new window', async () => {
    const foreignClient = makeClient('https://other.example/')
    const existingClient = makeClient(`${ORIGIN}/#/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        const port = transfer?.[0]
        if (port) {
          port.postMessage({ type: 'troupe:push-navigate-ack' })
          port.close()
        }
      })
    })
    const worker = loadPushWorker([foreignClient, existingClient])

    const { close } = await worker.fireNotificationClick({
      hostId: 'host-1',
      chatId: 'chat-9',
      url: 'https://evil.example/hijack'
    })

    expect(close).toHaveBeenCalledTimes(1)
    expect(existingClient.focus).toHaveBeenCalledTimes(1)
    expect(existingClient.postMessage).toHaveBeenCalledWith(
      {
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/?host=host-1&chat=chat-9'
      },
      [expect.anything()]
    )
    expect(existingClient.navigate).not.toHaveBeenCalled()
    expect(foreignClient.focus).not.toHaveBeenCalled()
    expect(worker.openWindow).not.toHaveBeenCalled()
  })

  it('notificationclick falls back to client.navigate when a booting existing client has no postMessage receiver', async () => {
    const bootingClient = makeClient(`${ORIGIN}/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        // Booting/older tab has no listener; close the unreceived port in the test harness.
        transfer?.[0]?.close()
      })
    })
    const worker = loadPushWorker([bootingClient])

    const { close } = await worker.fireNotificationClick({
      hostId: 'host-1',
      chatId: 'chat-9',
      url: 'https://evil.example/hijack'
    })

    expect(close).toHaveBeenCalledTimes(1)
    expect(bootingClient.focus).toHaveBeenCalledTimes(1)
    expect(bootingClient.postMessage).toHaveBeenCalledTimes(1)
    expect(bootingClient.navigate).toHaveBeenCalledTimes(1)
    expect(bootingClient.navigate).toHaveBeenCalledWith('/?host=host-1&chat=chat-9')
    expect(worker.openWindow).not.toHaveBeenCalled()
  })

  it('notificationclick falls back to openWindow when an unacknowledged client also fails to navigate', async () => {
    const bootingClient = makeClient(`${ORIGIN}/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        transfer?.[0]?.close()
      }),
      navigate: vi.fn(async () => {
        throw new Error('navigate unsupported')
      })
    })
    const worker = loadPushWorker([bootingClient])

    const { close } = await worker.fireNotificationClick({
      hostId: 'host-1',
      chatId: 'chat-9'
    })

    expect(close).toHaveBeenCalledTimes(1)
    expect(bootingClient.navigate).toHaveBeenCalledWith('/?host=host-1&chat=chat-9')
    expect(worker.openWindow).toHaveBeenCalledTimes(1)
    expect(worker.openWindow).toHaveBeenCalledWith('/?host=host-1&chat=chat-9')
  })

  it('notificationclick opens a new window with the relative deep link when no same-origin client exists', async () => {
    const foreignClient = makeClient('https://other.example/')
    const worker = loadPushWorker([foreignClient])

    const { close } = await worker.fireNotificationClick({
      hostId: 'host-1',
      chatId: 'chat-9',
      url: '/?host=host-1&chat=chat-9'
    })

    expect(close).toHaveBeenCalledTimes(1)
    expect(worker.openWindow).toHaveBeenCalledTimes(1)
    expect(worker.openWindow).toHaveBeenCalledWith('/?host=host-1&chat=chat-9')
  })

  it('notificationclick reuses a React window with a / deep link even when Rune was the last loaded client (#2380 v1a)', async () => {
    const reactClient = makeClient(`${ORIGIN}/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        const port = transfer?.[0]
        if (port) {
          port.postMessage({ type: 'troupe:push-navigate-ack' })
          port.close()
        }
      })
    })
    // The Rune client announced itself last, so preferredClient is 'rune' —
    // but the REUSED window is React, so its deep link must target `/`.
    const worker = loadPushWorker([reactClient], 'rune')

    await worker.fireNotificationClick({ hostId: 'host-1', chatId: 'chat-9' })

    expect(reactClient.postMessage).toHaveBeenCalledWith(
      {
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/?host=host-1&chat=chat-9'
      },
      [expect.anything()]
    )
    expect(reactClient.navigate).not.toHaveBeenCalled()
    expect(worker.openWindow).not.toHaveBeenCalled()
  })

  it('notificationclick reuses a Rune window with a /rune/ deep link even when React was the last loaded client (#2380 v1a)', async () => {
    const runeClient = makeClient(`${ORIGIN}/rune/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        const port = transfer?.[0]
        if (port) {
          port.postMessage({ type: 'troupe:push-navigate-ack' })
          port.close()
        }
      })
    })
    const worker = loadPushWorker([runeClient], 'react')

    await worker.fireNotificationClick({ hostId: 'host-1', chatId: 'chat-9' })

    expect(runeClient.postMessage).toHaveBeenCalledWith(
      {
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/rune/?host=host-1&chat=chat-9'
      },
      [expect.anything()]
    )
    expect(runeClient.navigate).not.toHaveBeenCalled()
    expect(worker.openWindow).not.toHaveBeenCalled()
  })

  it('notificationclick reuses a non-shell window with the preferred client deep link (#2380 v1a)', async () => {
    // A /preview/<token> tab is same-origin but is neither the React nor the
    // Rune shell: it must not inherit 'react' — it follows the preferred
    // client, like a cold openWindow.
    const previewClient = makeClient(`${ORIGIN}/preview/tok-123/`, {
      visibilityState: 'visible',
      postMessage: vi.fn((_msg: unknown, transfer?: MessagePort[]) => {
        const port = transfer?.[0]
        if (port) {
          port.postMessage({ type: 'troupe:push-navigate-ack' })
          port.close()
        }
      })
    })
    const runeWorker = loadPushWorker([previewClient], 'rune')

    await runeWorker.fireNotificationClick({ hostId: 'host-1', chatId: 'chat-9' })

    expect(previewClient.postMessage).toHaveBeenCalledWith(
      {
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/rune/?host=host-1&chat=chat-9'
      },
      [expect.anything()]
    )
    expect(runeWorker.openWindow).not.toHaveBeenCalled()

    // The same window with a React preference keeps the React link.
    const reactWorker = loadPushWorker([previewClient], 'react')
    previewClient.postMessage.mockClear()
    await reactWorker.fireNotificationClick({ hostId: 'host-1', chatId: 'chat-9' })
    expect(previewClient.postMessage).toHaveBeenCalledWith(
      {
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/?host=host-1&chat=chat-9'
      },
      [expect.anything()]
    )
    expect(reactWorker.openWindow).not.toHaveBeenCalled()
  })

  it('notificationclick never trusts data.url and falls back to / for backslash, protocol-relative, and external URLs', async () => {
    for (const craftedUrl of [
      '/\\evil.example/x',
      '//evil.example',
      'https://evil.example',
      'https://evil.example/x'
    ]) {
      const worker = loadPushWorker([])
      await worker.fireNotificationClick({ url: craftedUrl })
      expect(worker.openWindow).toHaveBeenCalledTimes(1)
      expect(worker.openWindow).toHaveBeenCalledWith('/')
    }
  })

  it('passes validated approve/reject actions and answer token into the notification', async () => {
    const worker = loadPushWorker()

    await worker.firePush({
      v: 1,
      eventId: 'perm-1',
      hostId: 'host-1',
      chatId: 'chat-1',
      kind: 'permission-needed',
      title: 'Troupe',
      body: 'Approval needed: Run tests',
      actions: [
        { action: 'approve', title: 'Approve' },
        { action: 'reject', title: 'Reject' }
      ],
      answerToken: 'token-1'
    })

    expect(worker.showNotification).toHaveBeenCalledWith('Troupe', {
      body: 'Approval needed: Run tests',
      tag: 'perm-1',
      actions: [
        { action: 'approve', title: 'Approve' },
        { action: 'reject', title: 'Reject' }
      ],
      data: {
        hostId: 'host-1',
        chatId: 'chat-1',
        url: '/?host=host-1&chat=chat-1',
        answerToken: 'token-1'
      }
    })
  })

  it('keeps a Reject-only action, and drops actions that offer Approve alone', async () => {
    const worker = loadPushWorker()
    const push = {
      v: 1,
      eventId: 'perm-hidden',
      hostId: 'host-1',
      chatId: 'chat-1',
      kind: 'permission-needed',
      title: 'Troupe',
      body: 'An agent needs you',
      answerToken: 'token-1'
    }

    await worker.firePush({ ...push, actions: [{ action: 'reject', title: 'Reject' }] })
    expect(worker.showNotification).toHaveBeenLastCalledWith(
      'Troupe',
      expect.objectContaining({
        actions: [{ action: 'reject', title: 'Reject' }],
        data: expect.objectContaining({ answerToken: 'token-1' })
      })
    )

    await worker.firePush({
      ...push,
      eventId: 'perm-approve-only',
      actions: [{ action: 'approve', title: 'Approve' }]
    })
    expect(worker.showNotification).toHaveBeenLastCalledWith(
      'Troupe',
      expect.not.objectContaining({ actions: expect.anything() })
    )
  })

  it('posts a click action and shows a small confirmation without opening the chat', async () => {
    const worker = loadPushWorker([])

    await worker.fireNotificationClick(
      {
        hostId: 'host-1',
        chatId: 'chat-1',
        url: '/?host=host-1&chat=chat-1',
        answerToken: 'token-1'
      },
      'approve'
    )

    expect(worker.fetchMock).toHaveBeenCalledWith('/api/push/answer', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      credentials: 'same-origin',
      body: JSON.stringify({ answerToken: 'token-1', action: 'approve' })
    })
    expect(worker.showNotification).toHaveBeenCalledWith('Troupe', {
      body: 'Permission approved',
      data: {
        hostId: 'host-1',
        chatId: 'chat-1',
        url: '/?host=host-1&chat=chat-1'
      }
    })
    expect(worker.openWindow).not.toHaveBeenCalled()
  })

  it('treats an already-answered 409 as confirmation and opens the chat when the post fails', async () => {
    const worker = loadPushWorker([])
    worker.fetchMock.mockResolvedValueOnce({ ok: false, status: 409 })
    await worker.fireNotificationClick({ hostId: 'host-1', answerToken: 'token-1' }, 'reject')
    expect(worker.showNotification).toHaveBeenCalledWith('Troupe', {
      body: 'Already answered',
      data: { hostId: 'host-1', chatId: null, url: null }
    })
    expect(worker.openWindow).not.toHaveBeenCalled()

    const failing = loadPushWorker([])
    failing.fetchMock.mockResolvedValueOnce({ ok: false, status: 401 })
    await failing.fireNotificationClick(
      { hostId: 'host-1', chatId: 'chat-1', answerToken: 'token-1' },
      'approve'
    )
    expect(failing.openWindow).toHaveBeenCalledWith('/?host=host-1&chat=chat-1')
  })
})
