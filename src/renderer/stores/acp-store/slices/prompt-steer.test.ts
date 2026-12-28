import { afterEach, describe, expect, it } from 'vitest'
import type { AcpState } from '../types'
import { _resetLandedSteersForTesting, parkSteer, queuedFileUris } from './prompt-steer'

const item = (id: string, uri: string) => ({
  id,
  createdAt: 1,
  blocks: [
    { type: 'text', text: id },
    { type: 'resource_link', name: id, uri }
  ]
})

describe('queuedFileUris', () => {
  afterEach(() => _resetLandedSteersForTesting())

  it('lists the files of held steers and of the queue, for that session only', () => {
    parkSteer('s1', item('held', 'file:///tmp/held.png'))
    parkSteer('s2', item('other', 'file:///tmp/other.png'))
    const state = {
      promptQueues: { s1: [item('queued', 'file:///tmp/queued.png')] }
    } as unknown as AcpState
    expect(queuedFileUris(state, 's1')).toEqual(['file:///tmp/held.png', 'file:///tmp/queued.png'])
    expect(queuedFileUris(state, 's3')).toEqual([])
  })
})
