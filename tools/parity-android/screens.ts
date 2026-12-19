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
  /** The tags whose bounds this screen compares (both sides record every tag they see). */
  tags: readonly string[]
}

const HEADER = ['shell-header', 'menu-button', 'new-chat-button'] as const
const COMPOSER = ['composer-input', 'composer-add', 'agent-picker', 'composer-send'] as const

export const SCREENS: readonly Screen[] = [
  {
    name: 'composer',
    theme: 'dark',
    title: 'New chat launcher: hero, composer input and agent picker',
    tags: [...HEADER, ...COMPOSER]
  },
  {
    name: 'picker',
    theme: 'dark',
    title: 'Agent and model picker sheet from the launcher',
    tags: ['picker-provider', 'picker-search']
  },
  {
    name: 'shell',
    theme: 'dark',
    title: 'Drawer: host row, section tabs, search field, chat rows and footer',
    tags: [
      'host-row',
      'drawer-sections',
      'drawer-search',
      'chat-row',
      'drawer-settings',
      'drawer-new-chat'
    ]
  },
  {
    name: 'chat',
    theme: 'dark',
    title: 'Chat transcript: a user message and a reply',
    tags: [...HEADER, ...COMPOSER]
  },
  {
    name: 'work',
    theme: 'dark',
    title: 'Finished turn with work rows, plan bar and rail',
    tags: [...HEADER, ...COMPOSER, 'plan-bar', 'rail', 'rail-subagents', 'rail-changes']
  },
  {
    name: 'hosts',
    theme: 'dark',
    title: 'Computers popover from the drawer host row: the saved hosts',
    tags: ['host-row', 'computer-row']
  },
  {
    name: 'chat-light',
    theme: 'light',
    title: 'Chat transcript in the light theme',
    tags: [...HEADER, ...COMPOSER]
  }
]

/**
 * Element tags compared by bounds. Android sets them with `Modifier.testTag`.
 * The PWA side finds each with a selector: its `data-testid` where the PWA has
 * one, else the narrowest stable selector (role, label or placeholder). Only
 * elements on top at their centre count, so a drawer hides the screen under it.
 */
/** A CSS selector, optionally narrowed to elements whose text starts with `text`. */
export type TagSpec = string | { css: string; text: string }

export const TAGS: Record<string, TagSpec> = {
  'shell-header': 'header',
  'menu-button': 'header button[aria-label="Open menu"]',
  'new-chat-button': 'header button[aria-label="New chat"]',
  'host-row': 'button[aria-label^="Switch host:"]',
  'drawer-sections': 'nav[aria-label="Sections"]',
  'drawer-search': 'input[placeholder^="Search chats"]',
  'chat-row': 'button[aria-label*=", created "]',
  'drawer-settings': 'button[aria-label="Settings"]',
  'drawer-new-chat': { css: 'button', text: 'New chat' },
  'composer-input': '[aria-label="Agent prompt"], [contenteditable="true"][role="textbox"]',
  'composer-add': 'button[aria-label="Add to chat"]',
  'composer-send': 'button[aria-label="Send message"], button[aria-label="Start agent chat"]',
  'agent-picker': '[data-testid="agent-model-selector-trigger"]',
  'plan-bar': 'button[aria-label^="Plan,"]',
  rail: '[aria-label="Session status"]',
  'rail-subagents': 'button[aria-label^="Subagents:"]',
  'rail-changes': 'button[aria-label^="Changes:"]',
  'computer-row': 'ul[aria-label="Saved hosts"] > li',
  'picker-provider': { css: '[data-testid="agent-model-selector-panel"] button', text: 'Provider' },
  'picker-search': ':has(> input[placeholder^="Search models"])'
}

export interface KnownNit {
  id: string
  screen: string
  tag: string
  note: string
}

/**
 * Known parity gaps, listed in every report. M6 closed the three from the D1 and F1 reviews
 * (search-fill, card-ring, settings-icon).
 */
export const KNOWN_NITS: readonly KnownNit[] = []
