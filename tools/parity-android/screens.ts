/**
 * The screens both captures draw, by name. The PWA capture (`capture-pwa.ts`)
 * and the Android Roborazzi `ParityScreensTest` write `<name>.png` and
 * `<name>.bounds.json`, and the report pairs the two sides by name.
 */

export type Theme = 'dark' | 'light'

export interface Screen {
  name: string
  theme: Theme
  /** What the screen shows, for the report. */
  title: string
}

export const SCREENS: readonly Screen[] = [
  { name: 'composer', theme: 'dark', title: 'New chat launcher: hero, composer input and agent picker' },
  { name: 'shell', theme: 'dark', title: 'Drawer: project row, search field, chat rows and footer' },
  { name: 'chat', theme: 'dark', title: 'Chat transcript: a user message and a reply' },
  { name: 'work', theme: 'dark', title: 'Finished turn with work rows, plan bar and rail' },
  { name: 'hosts', theme: 'dark', title: 'Computers sheet: the saved hosts' },
  { name: 'chat-light', theme: 'light', title: 'Chat transcript in the light theme' }
]

/**
 * Element tags compared by bounds. Android sets them with `Modifier.testTag`.
 * The PWA side finds each with a selector: its `data-testid` where the PWA has
 * one, else the narrowest stable selector (role, label or placeholder).
 */
export const TAGS: Record<string, string> = {
  'shell-header': 'header',
  'drawer-search': 'input[placeholder^="Search chats"]',
  'chat-row': '[data-testid^="chat-"]',
  'drawer-footer': '[data-testid="drawer-footer"], nav[aria-label="Drawer actions"]',
  'drawer-settings': 'button[aria-label="Settings"]',
  'composer': '[data-testid="composer"]',
  'composer-input': 'textarea',
  'agent-picker': '[data-testid="agent-model-selector-trigger"]',
  'user-message': '[data-testid^="message-turn:"]',
  'assistant-message': '[data-testid="agent-prose"]',
  'plan-bar': '[data-testid="plan-bar"], button[aria-label^="Plan"]',
  'tool-strip': '[data-testid="tool-strip"]',
  'computer-row': '[data-testid^="computer-row-"]'
}

/** The known parity nits seeded into every report until M6 fixes them. */
export const KNOWN_NITS = [
  {
    id: 'search-fill',
    screen: 'shell',
    tag: 'drawer-search',
    note: 'The drawer search field fill differs: the PWA field is a quiet well, the Android field paints a lighter fill.'
  },
  {
    id: 'card-ring',
    screen: 'shell',
    tag: 'chat-row',
    note: 'The chat row card ring differs: the PWA draws a hairline ring on the active row, Android does not.'
  },
  {
    id: 'settings-icon',
    screen: 'shell',
    tag: 'drawer-settings',
    note: 'The footer settings icon sits at the left edge on the PWA and inside the row on Android.'
  }
] as const
