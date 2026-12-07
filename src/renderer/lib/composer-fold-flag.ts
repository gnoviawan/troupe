/**
 * The docked chat composer opens on focus (one line at rest, two rows while
 * focused or holding a draft). On by default. To fall back to the always-open
 * composer, run `localStorage.setItem('termul.composerOpensOnFocus', '0')`,
 * then reopen the chat.
 */
export const COMPOSER_OPENS_ON_FOCUS_KEY = 'termul.composerOpensOnFocus'

export function isComposerOpensOnFocusEnabled(): boolean {
  if (typeof localStorage === 'undefined') return true
  try {
    return localStorage.getItem(COMPOSER_OPENS_ON_FOCUS_KEY) !== '0'
  } catch {
    return true
  }
}
