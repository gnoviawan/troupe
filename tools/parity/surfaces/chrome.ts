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
    title: 'Remote button and popover (share this computer, open another computer)',
    source: { overlay: ['components/RemoteAccessPopover.tsx'] },
    // Build contract 2026-12-18 slice A: one Remote button on every surface. The
    // seeded server is not on a Troupe account, so the popover shows "Remote
    // access is off" and how your other computers appear.
    steps: [
      DASHBOARD,
      step(
        'b-popover',
        [click(label('Remote'))],
        see(
          'Share this computer',
          'Remote access is off',
          'Set up',
          'Open another computer',
          'Sign in during setup and your other computers appear here.',
          'Remote access settings'
        )
      )
    ]
  },
  {
    id: 'remote.add-computer',
    area: 'remote',
    title: 'Add a computer sheet from the Remote popover and the host picker',
    source: { overlay: ['components/remote-access/AddComputerDialog.tsx'] },
    blocked:
      "the Remote popover offers it once this device is signed in to a Troupe account or has another computer saved, and the seeded world has neither; the phone drawer's host picker opens it too (remote.host-switcher)",
    steps: []
  },
  {
    id: 'remote.host-switcher',
    area: 'remote',
    title: 'Saved host switcher popover',
    source: { overlay: ['components/HostSwitcher.tsx'] },
    // Ends on Add a computer, which opens remote.add-computer, and Remote access settings.
    blocked:
      'opens from the phone drawer and the offline screen only; at desktop width the Remote popover lists the computers (remote.access)',
    steps: []
  },
  {
    id: 'remote.host-remove',
    area: 'remote',
    title: 'Remove host confirmation',
    source: { overlay: ['components/use-saved-host-actions.tsx'] },
    blocked:
      "opens from Remove on a saved computer (the Remote popover's … menu, the host picker); the seeded world saves no computer but this one",
    steps: []
  }
]
