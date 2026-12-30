import type { Surface } from '../types'

const NATIVE_WEBVIEW =
  'browser tabs are native webviews in the desktop app; the React web client cannot open one, so there is no web frame to compare'

/** A control of the browser tab's toolbar. The tab itself is `shell.browser`. */
const control = (id: string, title: string, files: string[]): Surface => ({
  id: `browser.${id}`,
  area: 'browser',
  title,
  source: { overlay: files },
  reference: 'tauri',
  blocked: NATIVE_WEBVIEW,
  steps: []
})

export const BROWSER: Surface[] = [
  control('screenshot-menu', 'Browser screenshot menu', ['components/browser/BrowserControls.tsx']),
  control('more-menu', 'Browser more menu', ['components/browser/BrowserMoreMenu.tsx']),
  control('zoom', 'Browser page zoom popover', ['components/browser/BrowserZoomControl.tsx']),
  control('annotation-menus', 'Annotation ruler orientation menu and annotation list', [
    'components/browser/AnnotationToolbar.tsx',
    'components/browser/AnnotationToolbar.tsx'
  ]),
  {
    // Rune marks agent and annotating tabs with a per-tab Stop (bd84f0bf); React has the same badge.
    id: 'browser.tab-badge',
    area: 'browser',
    title: 'Browser tab Agent and Annotating badge with its Stop',
    source: { journey: 'browser-tab-badge' },
    reference: 'tauri',
    blocked: NATIVE_WEBVIEW,
    steps: []
  }
]
