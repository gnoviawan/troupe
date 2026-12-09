import type { Surface } from '../types'
import { resetAlpha } from '../world'
import { click, css, DASHBOARD, label, openChat, rclick, see, step, wait, wheel } from './dsl'

/** The rail footer and the command palette. */
export const CHROME: Surface[] = [
  {
    id: 'theme.picker',
    area: 'theme',
    title: 'Colour theme picker',
    source: { overlay: ['components/ThemePicker.tsx'] },
    steps: [
      DASHBOARD,
      step('b-picker', [click(label('Color themes'))], see('Color Themes', 'Catppuccin Light'))
    ]
  },
  {
    id: 'shortcuts.menu',
    area: 'shortcuts',
    title: 'Keyboard shortcuts menu',
    source: { overlay: ['components/TitleBarShortcutsPopover.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-menu',
        [click(label('Open keyboard shortcuts menu'))],
        see('Shortcut Menu', 'Command palette')
      )
    ]
  },
  {
    id: 'palette.open',
    area: 'palette',
    title: 'Command palette from Search',
    source: { overlay: ['components/CommandPalette.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-open',
        [click(label('Search'))],
        see('New Terminal', 'Open a new shell in the active pane')
      )
    ]
  },
  {
    id: 'dialogs.report-bug',
    area: 'dialogs',
    title: 'Report a bug dialog',
    source: { overlay: ['components/bug-report/ReportBugDialog.tsx'] },
    steps: [DASHBOARD, step('b-dialog', [click(label('Report a bug'))], see('Report a bug'))]
  },
  {
    id: 'dialogs.text-context-menu',
    area: 'dialogs',
    title: 'Text field context menu',
    source: { overlay: ['components/GlobalContextMenu.tsx'] },
    prepare: resetAlpha,
    steps: [
      DASHBOARD,
      step('b-changes', [click(label('Changes'))], see('README.md')),
      step(
        'c-menu',
        [rclick(css('input[aria-label="Commit summary"]'))],
        see('Paste', 'Select All')
      )
    ]
  },
  {
    id: 'dialogs.external-link',
    area: 'dialogs',
    title: 'Open external link confirm',
    source: { overlay: ['components/external-link/ExternalLinkConfirm.tsx'] },
    steps: [
      DASHBOARD,
      // The transcript does not always rest at its end (#1991); from its top the link lands in one place.
      step(
        'b-open',
        [
          openChat,
          wait(1500),
          wheel(css('[data-slot="message-scroller-viewport"]'), -50_000),
          wait(500)
        ],
        see('Where else is the chat route parsed?')
      ),
      step(
        'c-confirm',
        [
          click({
            css: 'a[href^="https://reactrouter.com"]',
            // Rune mirrors the paragraph as one text run, and the diagram above holds the word too.
            mirror: { text: 'The router docs cover the hash variant', part: 'createHashRouter' }
          })
        ],
        see('Open external link?')
      )
    ]
  },
  {
    id: 'dialogs.whats-new',
    area: 'dialogs',
    title: "What's new after an update",
    source: { overlay: ['components/WhatsNewModal.tsx'] },
    blocked: 'opens once after the app updates to a newer version; the seeded world never updates',
    steps: []
  },
  {
    id: 'remote.access',
    area: 'remote',
    title: 'Remote agent access popover',
    source: { overlay: ['components/RemoteAccessPopover.tsx'] },
    reference: 'tauri',
    blocked:
      'the shared-live host is desktop only; the web client shows its connection status in that slot',
    steps: []
  },
  // React mounts components/HostSwitcher.tsx in #2531; keep journey source until #2531 lands on dev.
  {
    id: 'remote.host-switcher',
    area: 'remote',
    title: 'Saved host switcher popover',
    source: { journey: 'remote.host-switcher' },
    blocked:
      'waits for React HostSwitcher (#2531) to land on dev before the React reference has the Switch host button',
    steps: [DASHBOARD, step('b-switcher', [click(label('Switch host'))], see('Hosts', 'Add host'))]
  },
  {
    id: 'remote.host-remove',
    area: 'remote',
    title: 'Remove saved host confirmation',
    source: { journey: 'remote.host-remove' },
    blocked:
      'opens only when removing a saved remote host; the seeded world starts with no saved hosts',
    steps: []
  }
]
