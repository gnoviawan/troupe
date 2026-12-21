import vectors from '@shared/remote-access/device-groups-vectors.json'
import type { DevicePublic } from '@shared/types/generated/protocol'
import { describe, expect, it } from 'vitest'
import { groupDevices, STALE_AFTER_MS } from './device-groups'

const ids = (devices: DevicePublic[]): string[] => devices.map((d) => d.id)

describe('groupDevices vectors (shared with Rune model::device_groups)', () => {
  it('uses the same 30-day line', () => {
    expect(vectors.staleAfterMs).toBe(STALE_AFTER_MS)
  })

  for (const v of vectors.cases) {
    it(v.name, () => {
      const groups = groupDevices(v.devices as DevicePublic[], vectors.now, v.thisDeviceId)
      expect({
        active: ids(groups.active),
        stale: ids(groups.stale),
        legacy: ids(groups.legacy),
        removedCount: groups.removedCount
      }).toEqual(v.expect)
    })
  }
})
