import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  closeSignInTab,
  currentPageSignInRoute,
  oauthRedirectReturnsTo,
  openSignInTab,
  sendSignInTab,
  webSignInRoute
} from './web-oauth'

const APP = 'https://app.usetroupe.dev'

describe('oauthRedirectReturnsTo (mirrors the worker allowlist)', () => {
  it('returns only to the app address', () => {
    expect(oauthRedirectReturnsTo('https://app.usetroupe.dev/', APP)).toBe(true)
    expect(oauthRedirectReturnsTo('https://app.usetroupe.dev/c/host-1?x=1', APP)).toBe(true)
    expect(oauthRedirectReturnsTo('https://termul.example.com/', APP)).toBe(false)
    expect(oauthRedirectReturnsTo('https://app.usetroupe.dev.evil.test/', APP)).toBe(false)
    expect(oauthRedirectReturnsTo('http://app.usetroupe.dev/', APP)).toBe(false)
  })

  it('takes only pages under an app base path', () => {
    const app = 'https://example.test/troupe/'
    expect(oauthRedirectReturnsTo('https://example.test/troupe', app)).toBe(true)
    expect(oauthRedirectReturnsTo('https://example.test/troupe/c/1', app)).toBe(true)
    expect(oauthRedirectReturnsTo('https://example.test/other', app)).toBe(false)
    expect(oauthRedirectReturnsTo('https://example.test/trouper', app)).toBe(false)
  })

  it('returns to a loopback page only with dev auth or a loopback app', () => {
    expect(oauthRedirectReturnsTo('http://localhost:5173/', APP)).toBe(false)
    expect(oauthRedirectReturnsTo('http://localhost:5173/', APP, true)).toBe(true)
    expect(oauthRedirectReturnsTo('http://127.0.0.1:3000/', 'http://localhost:5173')).toBe(true)
    expect(oauthRedirectReturnsTo('http://[::1]:3000/', 'http://localhost:5173')).toBe(true)
    expect(oauthRedirectReturnsTo('https://localhost:5173/', APP, true)).toBe(false)
  })

  it('never returns to unsafe or unreadable pages', () => {
    for (const page of [
      'not a url',
      'ftp://app.usetroupe.dev/',
      'https://user:pw@app.usetroupe.dev/',
      'https://app.usetroupe.dev/\\evil',
      'https://app.usetroupe.dev//evil.test/'
    ]) {
      expect(oauthRedirectReturnsTo(page, APP), page).toBe(false)
    }
    expect(oauthRedirectReturnsTo('https://app.usetroupe.dev/', 'not a url')).toBe(false)
  })
})

describe('webSignInRoute', () => {
  it('polls on a self-hosted server and redirects on the app', () => {
    expect(webSignInRoute('https://termul.example.com/', APP)).toBe('poll')
    expect(webSignInRoute('https://app.usetroupe.dev/', APP)).toBe('redirect')
    expect(webSignInRoute('https://app.example.org/', 'https://app.example.org')).toBe('redirect')
  })

  it('reads this page, with the hosted app address until meta loads', () => {
    const here = window.location.origin
    // The test page is not the hosted app.
    expect(currentPageSignInRoute(null)).toBe('poll')
    expect(currentPageSignInRoute({ appPublicUrl: here })).toBe('redirect')
    expect(currentPageSignInRoute({ appPublicUrl: '' })).toBe('poll')
  })
})

describe('the sign-in tab', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('opens a blank tab inside the click and cuts it off from this page', () => {
    const tab = { opener: window, closed: false, location: { href: 'about:blank' } }
    const open = vi.spyOn(window, 'open').mockReturnValue(tab as unknown as Window)
    expect(openSignInTab()).toBe(tab)
    expect(open).toHaveBeenCalledWith('about:blank', '_blank')
    expect(tab.opener).toBeNull()
  })

  it('is null when the browser blocks it', () => {
    vi.spyOn(window, 'open').mockReturnValue(null)
    expect(openSignInTab()).toBeNull()
    vi.spyOn(window, 'open').mockImplementation(() => {
      throw new Error('blocked')
    })
    expect(openSignInTab()).toBeNull()
  })

  it('sends an open tab to GitHub; no tab or a closed one says so', () => {
    const tab = { closed: false, location: { href: 'about:blank' } } as unknown as Window
    expect(sendSignInTab(tab, 'https://connect.test/v1/auth/github/start?poll_ticket=t')).toBe(true)
    expect(tab.location.href).toBe('https://connect.test/v1/auth/github/start?poll_ticket=t')
    expect(sendSignInTab(null, 'https://x.test/')).toBe(false)
    expect(sendSignInTab({ closed: true } as Window, 'https://x.test/')).toBe(false)
  })

  it('closes an unused tab', () => {
    const close = vi.fn()
    closeSignInTab({ closed: false, close } as unknown as Window)
    expect(close).toHaveBeenCalled()
    expect(() => closeSignInTab(null)).not.toThrow()
  })
})
