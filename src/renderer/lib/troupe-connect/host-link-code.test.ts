import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import {
  captureHostLinkCode,
  clearPendingHostLinkCode,
  readPendingHostLinkCode
} from './host-link-code'

describe('captureHostLinkCode', () => {
  beforeEach(() => {
    clearPendingHostLinkCode()
  })
  afterEach(() => {
    window.history.replaceState(null, '', '/')
  })

  it('moves the code from /link?code= into session storage and out of the address bar', () => {
    window.history.replaceState(null, '', '/link?code=abc123')
    captureHostLinkCode(true)
    expect(readPendingHostLinkCode()).toBe('abc123')
    expect(window.location.pathname).toBe('/')
    expect(window.location.search).toBe('')
    expect(window.location.href).not.toContain('abc123')
  })

  it('does nothing outside the hosted web app', () => {
    window.history.replaceState(null, '', '/link?code=abc123')
    captureHostLinkCode(false)
    expect(readPendingHostLinkCode()).toBeNull()
    expect(window.location.search).toBe('?code=abc123')
  })

  it('leaves other pages and their query alone', () => {
    window.history.replaceState(null, '', '/?code=not-a-link')
    captureHostLinkCode(true)
    expect(readPendingHostLinkCode()).toBeNull()
    expect(window.location.search).toBe('?code=not-a-link')
  })
})
