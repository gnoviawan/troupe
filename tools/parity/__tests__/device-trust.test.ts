import { expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { RUNE_SHELL_SURFACES } from '../drivers/rune-apps'
import { SURFACES } from '../surfaces'
import { DEVICE_TRUST_COPY_PARITY, DEVICE_TRUST_SURFACES } from '../surfaces/device-trust'
import { AREA_WEIGHTS } from '../weights'

const REPO_ROOT = path.resolve(import.meta.dir, '../../..')

test('device-trust parity surfaces have unique ids, weighted areas, and driven or blocked steps', () => {
  const ids = DEVICE_TRUST_SURFACES.map((surface) => surface.id)
  expect(new Set(ids).size).toBe(ids.length)
  expect(ids).toEqual([
    'device-trust.paired-devices',
    'device-trust.device-approval',
    'device-trust.device-approval-on',
    'device-trust.new-device-notice',
    'device-trust.view-only-banner',
    'device-trust.pairing-qr',
    'device-trust.revoke-confirm',
    'device-trust.pending-approval',
    'device-trust.rejected'
  ])

  for (const surface of DEVICE_TRUST_SURFACES) {
    const names = surface.steps.map((step) => step.name)
    expect({
      id: surface.id,
      driven: names.length > 0 || Boolean(surface.blocked ?? surface.pending),
      unique: new Set(names).size === names.length
    }).toEqual({ id: surface.id, driven: true, unique: true })
    expect(AREA_WEIGHTS[surface.area]).toBeGreaterThan(0)
  }
})

test('device-trust surfaces are registered in SURFACES and RUNE_SHELL_SURFACES', () => {
  const registeredIds = new Set(SURFACES.map((surface) => surface.id))
  for (const surface of DEVICE_TRUST_SURFACES) {
    expect(registeredIds.has(surface.id), surface.id).toBe(true)
  }
  expect(RUNE_SHELL_SURFACES.has('settings.app-about')).toBe(true)
  expect(RUNE_SHELL_SURFACES.has('device-trust.paired-devices')).toBe(true)
  expect(RUNE_SHELL_SURFACES.has('device-trust.device-approval')).toBe(true)
  expect(RUNE_SHELL_SURFACES.has('device-trust.device-approval-on')).toBe(true)
  expect(RUNE_SHELL_SURFACES.has('device-trust.pairing-qr')).toBe(false)
})

test('every literal copy string in DEVICE_TRUST_COPY_PARITY matches Rune model::device_trust::copy', () => {
  const rustModel = readFileSync(
    path.join(REPO_ROOT, 'apps/rune/crates/model/src/device_trust.rs'),
    'utf8'
  )
  for (const [key, literal] of Object.entries(DEVICE_TRUST_COPY_PARITY)) {
    expect(rustModel, key).toContain(`"${literal}"`)
  }
})
