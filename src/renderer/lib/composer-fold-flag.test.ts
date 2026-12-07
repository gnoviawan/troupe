import { beforeEach, describe, expect, it } from 'vitest'
import { COMPOSER_OPENS_ON_FOCUS_KEY, isComposerOpensOnFocusEnabled } from './composer-fold-flag'

describe('isComposerOpensOnFocusEnabled', () => {
  beforeEach(() => localStorage.removeItem(COMPOSER_OPENS_ON_FOCUS_KEY))

  it('is on by default', () => {
    expect(isComposerOpensOnFocusEnabled()).toBe(true)
  })

  it('stays on when the key is 1', () => {
    localStorage.setItem(COMPOSER_OPENS_ON_FOCUS_KEY, '1')
    expect(isComposerOpensOnFocusEnabled()).toBe(true)
  })

  it('falls back to the always-open composer when the key is 0', () => {
    localStorage.setItem(COMPOSER_OPENS_ON_FOCUS_KEY, '0')
    expect(isComposerOpensOnFocusEnabled()).toBe(false)
  })
})
