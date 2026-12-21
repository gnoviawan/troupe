import vectors from '@shared/remote-access/this-device-vectors.json'
import { describe, expect, it } from 'vitest'
import { describeThisDevice } from './describe-this-device'

describe('describeThisDevice vectors (shared with Rune model::this_device)', () => {
  for (const v of vectors.cases) {
    it(`${v.app ?? 'browser'}: ${v.input || '(empty)'} -> ${v.name}`, () => {
      expect(describeThisDevice(v.input, v.app)).toBe(v.name)
    })
  }
})
