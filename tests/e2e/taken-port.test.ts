import { describe, expect, it, vi } from 'vitest'
import { launchOnPort, StartupExit } from './taken-port'

const taken = (): StartupExit =>
  new StartupExit(1, 'troupe-server: Address already in use (os error 98)')
const opts = { attempts: 3, waitMs: 0 }

// Another test process can take the port between the moment it was found free and the server's
// start. That says nothing about the server, and must not fail a test of it.
describe('launchOnPort', () => {
  it('tries again while another process has the port', async () => {
    const launch = vi.fn().mockRejectedValueOnce(taken()).mockRejectedValueOnce(taken())
    await launchOnPort(launch.mockResolvedValue(undefined), opts)
    expect(launch).toHaveBeenCalledTimes(3)
  })

  it('gives up after the last attempt, with the reason', async () => {
    const error = taken()
    const launch = vi.fn().mockRejectedValue(error)
    await expect(launchOnPort(launch, opts)).rejects.toBe(error)
    expect(launch).toHaveBeenCalledTimes(3)
  })

  it.each([
    ['another reason to end', new StartupExit(1, 'the data folder is in use (os error 11)')],
    ['a server that is never ready', new Error('Address already in use was not the reason')]
  ])('fails at once for %s', async (_, error) => {
    const launch = vi.fn().mockRejectedValue(error)
    await expect(launchOnPort(launch, opts)).rejects.toBe(error)
    expect(launch).toHaveBeenCalledTimes(1)
  })
})
