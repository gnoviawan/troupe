import { describe, expect, it } from 'vitest'
import { effectiveHostWrites, shownDeviceAccess } from './effective-writes'

describe('effectiveHostWrites', () => {
  it.each([
    ['unrestricted', true, true],
    ['unrestricted', false, false],
    ['unrestricted', null, null],
    ['view-only', true, false],
    ['off', true, false],
    ['unresolved', true, null],
    ['unresolved', false, null]
  ] as const)('policy %s, host %o -> %o', (policy, host, expected) => {
    expect(effectiveHostWrites(policy, host)).toBe(expected)
  })
})

describe('shownDeviceAccess', () => {
  it('shows Make changes only while the host allows changes', () => {
    expect(shownDeviceAccess('full-control', true)).toBe('full-control')
    expect(shownDeviceAccess('full-control', false)).toBe('view-only')
    expect(shownDeviceAccess('full-control', null)).toBe('view-only')
    expect(shownDeviceAccess('view-only', true)).toBe('view-only')
  })
})
