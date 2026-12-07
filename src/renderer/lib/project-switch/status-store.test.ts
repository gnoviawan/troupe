import { afterEach, describe, expect, it, vi } from 'vitest'

vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))

import { useProjectSwitchStatus, whenProjectSwitchSettled } from './status-store'

describe('whenProjectSwitchSettled', () => {
  afterEach(() => {
    vi.useRealTimers()
    useProjectSwitchStatus.setState({ pending: null, failed: null })
  })

  it('resolves at once when nothing is pending for the project', async () => {
    await expect(whenProjectSwitchSettled('p1', 100)).resolves.toBe('settled')
  })

  it('resolves when the pending switch lands', async () => {
    useProjectSwitchStatus.setState({ pending: { projectId: 'p1' } })
    const settled = whenProjectSwitchSettled('p1', 1_000)
    useProjectSwitchStatus.setState({ pending: null })
    await expect(settled).resolves.toBe('settled')
  })

  it('gives up after the timeout instead of hanging on a switch that never reports back', async () => {
    vi.useFakeTimers()
    useProjectSwitchStatus.setState({ pending: { projectId: 'p1' } })
    const settled = whenProjectSwitchSettled('p1', 500)
    await vi.advanceTimersByTimeAsync(500)
    await expect(settled).resolves.toBe('timeout')
  })
})
