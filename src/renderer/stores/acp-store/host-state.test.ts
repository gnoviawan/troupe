import { expect, it, vi } from 'vitest'
import { createStore } from 'zustand'
import { setActiveHostId } from '@/lib/host-context'
import { isolateAcpHostState } from './host-state'
import { activeWirePromptTurns, busyQueueRetries } from './shared-state'
import type { AcpState } from './types'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

it('parks literal c1 transcripts and queues when switching A -> B -> A', () => {
  vi.useFakeTimers()
  setActiveHostId('A')
  const flush = vi.fn()
  const resumeBusyRetry = vi.fn((id: string) => {
    const retry = busyQueueRetries.get(id)
    if (retry) retry.timer = setTimeout(flush, 1000)
  })
  const store = createStore(() => ({
    messages: {},
    promptQueues: {},
    toolCalls: {},
    plans: {},
    promptCommandStates: {},
    sessions: {},
    activeSessionId: null,
    flush
  }))
  const unsubscribe = isolateAcpHostState(
    store as unknown as Parameters<typeof isolateAcpHostState>[0],
    { resumeBusyRetry }
  )
  const a = {
    messages: {
      c1: [{ id: 'mA', role: 'user', blocks: [{ type: 'text', text: 'transcript A' }] }]
    },
    promptQueues: { c1: [{ id: 'qA', blocks: [{ type: 'text', text: 'queued A' }] }] }
  }
  store.setState(a as unknown as Partial<AcpState>)
  activeWirePromptTurns.set('c1', 'turn-A')
  busyQueueRetries.set('c1', { attempts: 1, timer: setTimeout(flush, 1000) })
  setActiveHostId('B')
  expect(store.getState().messages).toEqual({})
  expect(store.getState().promptQueues).toEqual({})
  expect(store.getState().flush).toBe(flush)
  expect(activeWirePromptTurns.get('c1')).toBeUndefined()
  vi.advanceTimersByTime(5000)
  expect(flush).not.toHaveBeenCalled()
  store.setState({
    messages: { c1: [{ id: 'mB', blocks: [{ type: 'text', text: 'transcript B' }] }] },
    promptQueues: { c1: [{ id: 'qB', blocks: [{ type: 'text', text: 'queued B' }] }] }
  })
  setActiveHostId('A')
  expect(activeWirePromptTurns.get('c1')).toBe('turn-A')
  expect(resumeBusyRetry).toHaveBeenCalledWith('c1')
  vi.advanceTimersByTime(1000)
  expect(flush).toHaveBeenCalledTimes(1)
  expect(store.getState().messages).toEqual(a.messages)
  expect(store.getState().promptQueues).toEqual(a.promptQueues)
  setActiveHostId('B')
  expect(store.getState().promptQueues).toEqual({
    c1: [{ id: 'qB', blocks: [{ type: 'text', text: 'queued B' }] }]
  })
  unsubscribe()
  setActiveHostId('local')
  vi.useRealTimers()
})
