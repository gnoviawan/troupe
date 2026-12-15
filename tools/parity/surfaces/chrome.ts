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
      step('b-picker', [click(label('Color themes'))], see('Color themes', 'Catppuccin Light'))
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
        see('Shortcut menu', 'Command palette')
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
    title: 'Remote access popover (status, share, Let my devices make changes)',
    source: { overlay: ['components/RemoteAccessPopover.tsx'] },
    reference: 'tauri',
    blocked:
      'the shared-live host is desktop only; the web client shows its connection status in that slot',
    steps: []
  },
  {
    id: 'remote.server-qr-popover',
    area: 'remote',
    title: 'Connect another device popover (server QR code)',
    source: { overlay: ['components/ServerQrPopover.tsx'] },
    steps: [
      DASHBOARD,
      step(
        'b-popover',
        [click(label('Show server QR code'))],
        see(
          'Connect another device',
          'Scan the QR code to pair a phone or tablet with this Troupe server.'
        )
      )
    ]
  },
  {
    id: 'remote.host-switcher',
    area: 'remote',
    title: 'Saved host switcher popover',
    source: { overlay: ['components/HostSwitcher.tsx'] },
    // #2840 R2 + N2: both clients title it "Computers" and end on "Remote access settings".
    steps: [
      DASHBOARD,
      step(
        'b-switcher',
        [click(label('Switch host'))],
        see('Computers', 'Add host', 'Remote access settings')
      )
    ]
  },
  {
    id: 'remote.host-remove',
    area: 'remote',
    title: 'Remove saved host confirmation',
    source: { overlay: ['components/HostSwitcher.tsx'] },
    steps: [
      DASHBOARD,
      step('b-switcher', [click(label('Switch host'))], see('Computers', 'Add host')),
      step(
        'c-confirm',
        [click(label('Remove Troupe'))],
        see(
          'Remove host',
          'Remove "Troupe" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected.',
          'Cancel',
          'Remove'
        )
      )
    ]
  }
]
