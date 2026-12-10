import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '../acp-transport/types'
import {
  getPushStatus,
  PUSH_BOTH_OFF_MESSAGE,
  PUSH_MOVE_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  subscribeToPush,
  unsubscribeFromPush,
  urlBase64ToUint8Array
} from '../push'
import { createFixture, TEST_VAPID_PUBLIC_KEY, TEST_VAPID_PUBLIC_KEY_2 } from './push-fixture'

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

describe('renderer push move and recovery', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })
  it('asks to confirm moving push when another host owns the browser subscription with a different VAPID key, then supersedes the old host on confirm', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null
    })

    // 1. Subscribe Work Mac (host-b) with KEY_1.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect(await subscribeToPush({ hideContent: false, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac'
    })

    // 2. Switch to Home Mini (host-a) with distinct KEY_2.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
    })

    // 3. Attempting to subscribe without confirmation returns needsMoveConfirmation
    //    and leaves Work Mac's browser subscription completely untouched.
    const promptResult = await subscribeToPush({ hideContent: true, env: fixture.env })
    expect(promptResult).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      needsMoveConfirmation: true,
      message:
        'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
    })
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledTimes(1)

    // Work Mac is still ON if the user cancels.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac'
    })

    // 4. Confirming move on Home Mini unsubscribes Work Mac's browser endpoint,
    //    subscribes with KEY_2, registers Home Mini, and marks Work Mac superseded.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    const moved = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })
    expect(moved).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(2)
    expect(fixture.pushSubscribeBrowser).toHaveBeenLastCalledWith({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    expect(fixture.transport.pushSubscribe).toHaveBeenLastCalledWith({
      subscription: {
        endpoint: 'https://push.example/sub/124',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: true
    })

    // 5. Work Mac now shows OFF with a superseded note, and unsubscribing on Work Mac
    //    is a safe no-op that never revokes Home Mini's active browser endpoint.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null,
      supersededBy: { hostId: 'host-a', hostName: 'Home Mini' },
      activeOtherHost: { hostId: 'host-a', hostName: 'Home Mini' },
      message:
        'Push notifications are off here because push was moved to Home Mini in this browser.'
    })
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
  })

  it('detects a different-VAPID host even when the browser omits options.applicationServerKey', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null
    })
    fixture.setHideApplicationServerKey(true)

    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ env: fixture.env })).state).toBe('on')

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })

    // Even without options.applicationServerKey, stored publicKey mismatch forces confirmation.
    const prompt = await subscribeToPush({ env: fixture.env })
    expect(prompt).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      needsMoveConfirmation: true,
      message:
        'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
    })
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()

    // Confirm replaces the endpoint with KEY_2 instead of reusing the wrong-key endpoint.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    expect(await subscribeToPush({ replaceOtherHost: true, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(2)
  })

  it('restores the old host and offers Retry when step (b) pushManager.subscribe fails during a confirmed move', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null,
      registerSubscriptionForHost
    })

    // 1. Subscribe Work Mac (host-b) with KEY_1.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // 2. Verify in-progress marker is persisted BEFORE step (a) unsubscribes the old endpoint,
    //    and Work Mac is NOT marked superseded yet.
    let markerSeenAtStepA: string | null = null
    let oldRecordAtStepA: Record<string, unknown> | null = null
    const origBrowserUnsub = fixture.browserUnsubscribe.getMockImplementation()!
    fixture.browserUnsubscribe.mockImplementationOnce(async () => {
      markerSeenAtStepA = fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)
      const map = JSON.parse(fixture.storage.getItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY) || '{}')
      oldRecordAtStepA = map['host-b'] ?? null
      return origBrowserUnsub()
    })

    // 3. Fail step (b) on Home Mini (KEY_2), then allow restore (KEY_1) to succeed.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    fixture.pushSubscribeBrowser.mockRejectedValueOnce(new Error('Push service unavailable'))

    const failed = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })

    expect(markerSeenAtStepA).not.toBeNull()
    expect(JSON.parse(markerSeenAtStepA!)).toEqual({
      newHostId: 'host-a',
      newHostName: 'Home Mini',
      newHideContent: true,
      oldHostId: 'host-b',
      oldHostName: 'Work Mac',
      oldSubscriptionId: 'sub-work-mac',
      oldEndpoint: 'https://push.example/sub/123',
      oldPublicKey: TEST_VAPID_PUBLIC_KEY,
      oldHideContent: false,
      phase: 'moving'
    })
    expect(
      (oldRecordAtStepA as { supersededByHostId?: string } | null)?.supersededByHostId
    ).toBeUndefined()

    // New host returns error with retryMove=true and honest message.
    expect(failed).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: undefined,
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    })

    // Restore re-subscribed browser with Work Mac's KEY_1 and re-registered new endpoint with host-b.
    expect(fixture.pushSubscribeBrowser).toHaveBeenLastCalledWith({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    expect(registerSubscriptionForHost).toHaveBeenCalledWith('host-b', {
      subscription: {
        endpoint: 'https://push.example/sub/124',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: false
    })
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    // Old host stays ON with restored subscription id and endpoint.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-restored'
    })
  })

  it('restores the old host and offers Retry when step (c) new-host push.subscribe fails during a confirmed move', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored-c' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null,
      registerSubscriptionForHost
    })

    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    // Step (c) fails on Home Mini after step (b) already created a new-key browser subscription.
    fixture.transport.pushSubscribe.mockRejectedValueOnce(
      new AcpTransportError('PUSH_STORAGE', 'host write failed')
    )

    const failed = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })

    expect(failed).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: 'PUSH_STORAGE',
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    })
    // Unsubscribed twice: step (a) old endpoint + cleanup of orphaned step (b) endpoint before restore.
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(2)
    expect(registerSubscriptionForHost).toHaveBeenCalledWith('host-b', {
      subscription: {
        endpoint: 'https://push.example/sub/125',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: false
    })
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-restored-c'
    })
  })

  it('marks both hosts off with the literal both-off notice when both the move and rollback fail', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const registerSubscriptionForHost = vi.fn(async () => {
      throw new Error('Work Mac unreachable')
    })
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null,
      registerSubscriptionForHost
    })

    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockRejectedValueOnce(
      new AcpTransportError('PUSH_STORAGE', 'host write failed')
    )

    const failed = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })

    expect(failed).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: 'PUSH_STORAGE',
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    })
    expect(failed.message).toBe(PUSH_BOTH_OFF_MESSAGE)
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
    expect(await fixture.getSubscription()).toBeNull()

    // Neither host may claim On for a dead endpoint; both show off + literal both-off message.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null,
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    })
    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    })

    // Turning push on again clears the both-off notice cleanly.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini-fresh' })
    expect(await subscribeToPush({ hideContent: true, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini-fresh'
    })
  })

  it('resumes recovery after a reload mid-move from the persisted in-progress marker', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-reload-restored' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null,
      registerSubscriptionForHost
    })

    // 1. Work Mac subscribed previously.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // 2. Simulate reload right after step (b): old endpoint revoked, orphaned new-key browser
    //    subscription exists, and the in-progress move marker is still in localStorage.
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      JSON.stringify({
        newHostId: 'host-a',
        newHostName: 'Home Mini',
        newHideContent: true,
        oldHostId: 'host-b',
        oldHostName: 'Work Mac',
        oldSubscriptionId: 'sub-work-mac',
        oldEndpoint: 'https://push.example/sub/123',
        oldPublicKey: TEST_VAPID_PUBLIC_KEY,
        oldHideContent: false
      })
    )
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })

    // 3. Reloaded page on Home Mini calls getPushStatus -> resumes recovery, restores Work Mac.
    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    })
    expect(registerSubscriptionForHost).toHaveBeenCalledWith('host-b', {
      subscription: {
        endpoint: 'https://push.example/sub/125',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: false
    })
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-reload-restored'
    })

    // 4. Reload mid-move when restore also fails marks both hosts off honestly.
    registerSubscriptionForHost.mockRejectedValueOnce(new Error('Work Mac offline'))
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      JSON.stringify({
        newHostId: 'host-a',
        newHostName: 'Home Mini',
        newHideContent: true,
        oldHostId: 'host-b',
        oldHostName: 'Work Mac',
        oldSubscriptionId: 'sub-work-mac-reload-restored',
        oldEndpoint: 'https://push.example/sub/125',
        oldPublicKey: TEST_VAPID_PUBLIC_KEY,
        oldHideContent: false
      })
    )
    await fixture.browserUnsubscribe()

    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    })
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null,
      bothOff: true,
      message: 'Push is off for both hosts. Turn it on again.'
    })
    expect(await fixture.getSubscription()).toBeNull()
  })
  it('aborts a confirmed move before revoking the old endpoint when the in-progress marker cannot be saved', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null
    })

    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // Writes now fail (private mode / quota): recovery could never resume, so
    // the destructive step must not run.
    fixture.storage.setFailWrites(true)
    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })

    const aborted = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })

    expect(aborted).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: 'PUSH_PERSIST_FAILED',
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        "Couldn't save notification settings on this device. Push notifications stay on for Work Mac in this browser."
    })
    // Work Mac's endpoint and registration are untouched.
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledTimes(1)

    fixture.storage.setFailWrites(false)
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac'
    })
  })

  it('serializes boot move recovery ahead of a user toggle so the toggle waits and exactly one host stays on', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null,
      registerSubscriptionForHost
    })

    // 1. Work Mac subscribed before the reload.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // 2. Reload right after step (b): old endpoint revoked, orphaned new-key
    //    browser subscription, marker still present.
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      JSON.stringify({
        newHostId: 'host-a',
        newHostName: 'Home Mini',
        newHideContent: true,
        oldHostId: 'host-b',
        oldHostName: 'Work Mac',
        oldSubscriptionId: 'sub-work-mac',
        oldEndpoint: 'https://push.example/sub/123',
        oldPublicKey: TEST_VAPID_PUBLIC_KEY,
        oldHideContent: false
      })
    )
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })

    // 3. Hold recovery inside its old-host re-registration.
    let releaseRecovery!: () => void
    const recoveryGate = new Promise<void>((resolve) => {
      releaseRecovery = resolve
    })
    let countsAtGate: {
      browserSubscribes: number
      browserUnsubscribes: number
      hostRegistrations: number
    } | null = null
    registerSubscriptionForHost.mockImplementationOnce(async () => {
      countsAtGate = {
        browserSubscribes: fixture.pushSubscribeBrowser.mock.calls.length,
        browserUnsubscribes: fixture.browserUnsubscribe.mock.calls.length,
        hostRegistrations: fixture.transport.pushSubscribe.mock.calls.length
      }
      await recoveryGate
      return { id: 'sub-work-mac-restored' }
    })

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    const bootStatus = getPushStatus(fixture.env)
    await vi.waitFor(() => expect(registerSubscriptionForHost).toHaveBeenCalledTimes(1))

    // 4. The user toggles push on for Home Mini while recovery is still running.
    const toggle = subscribeToPush({ hideContent: true, replaceOtherHost: true, env: fixture.env })

    // The toggle is queued behind recovery: nothing new touched the browser or
    // either host yet, so recovery cannot unwind the user's fresh subscription.
    expect(countsAtGate).toEqual({
      browserSubscribes: 3,
      browserUnsubscribes: 2,
      hostRegistrations: 1
    })
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(3)
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(2)
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledTimes(1)

    releaseRecovery()
    expect(await bootStatus).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    })

    // 5. Now the queued toggle runs, moving the restored endpoint to Home Mini.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    expect(await toggle).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })

    // Exactly one host is on, and it owns the live browser subscription.
    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null,
      supersededBy: { hostId: 'host-a', hostName: 'Home Mini' },
      activeOtherHost: { hostId: 'host-a', hostName: 'Home Mini' },
      message:
        'Push notifications are off here because push was moved to Home Mini in this browser.'
    })
    const live = await fixture.getSubscription()
    expect(live?.endpoint).toBe('https://push.example/sub/126')
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(3)
  })
})
