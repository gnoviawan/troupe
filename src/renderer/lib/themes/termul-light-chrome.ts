import { TERMUL_BLUE, TERMUL_LIGHT_BRAND_TOKENS } from './termul-brand'
import type { ThemeChrome } from './types'

/*
 * Troupe Light: pure neutral grays (chroma 0, no blue cast). The main panel is
 * white and the rail sits one step down, split by a 0.5px hairline. Raised
 * surfaces stay white and take their edge from a shadow ring (tactile), not a
 * fill change. Every shadow is drawn in INK, never pure black.
 */

/** Main panel, chat and terminal. */
const PAGE = '#ffffff'
/** Raised panels, menus and dialogs. Their shadow ring separates them. */
export const CONTAINER = '#ffffff'
/** Rail and title bar, one step below the white main panel. */
const SHELL = '#f5f5f5'
/** Hover wash, chips, inline code. */
const COMPONENT = '#f0f0f0'
/** Recessed wells: fields, code blocks, the composer tray. */
const RECESSED = '#f3f3f3'
/** Hairline, always drawn at 0.5px. */
const BORDER = '#e3e3e3'
/** Input outlines. */
const BORDER_STRONG = '#e0e0e0'
/** Primary copy: 17.9:1 on white, 16.4:1 on the rail. */
const INK = '#171717'
/** Secondary copy (row labels, tab titles): 8.5:1 on white, 7.8:1 on the rail. */
const SECONDARY_INK = '#4d4d4d'
/** Muted copy (meta, icons): 5.3:1 on white, 4.9:1 on the rail. */
const MUTED_INK = '#6b6b6b'

/** Tactile control: a 1px ink ring at 8% and a 12% drop. Keycaps, tabs, chips. */
export const S_CONTROL = `0 0 0 1px ${INK}14, 0 1px 2px ${INK}1f`
/** Tactile card: the control ring at 7% plus one short drop. Cards, composer. */
export const S_CARD = `0 0 0 1px ${INK}12, 0 1px 2px ${INK}1a, 0 3px 4px -2px ${INK}0f`
/** Small raised items: a 0.5px ring and a short drop. */
export const S_DEFAULT = `0 0 0 0.5px ${INK}0f, 0 1px 1px -1px ${INK}1a, 0 1px 2px 0 ${INK}0d`
/** Popovers, menus, tooltips. */
const S_LARGE = `0 0 0 0.5px ${INK}0f, 0 2px 3px -2px ${INK}0f, 0 3px 12px -4px ${INK}1a, 0 4px 16px -8px ${INK}0d`
/** Dialogs, sheets, the command palette. */
const S_EXTRA_LARGE = `0 0 0 0.5px ${INK}0f, 0 8px 40px 0 ${INK}0d, 0 12px 32px -16px ${INK}26`

function termulLightChrome(): ThemeChrome {
  return {
    background: PAGE,
    card: CONTAINER,
    elevated: CONTAINER,
    secondary: COMPONENT,
    sidebar: SHELL,
    muted: RECESSED,
    border: BORDER,
    input: BORDER_STRONG,
    foreground: INK,
    secondaryForeground: SECONDARY_INK,
    mutedForeground: MUTED_INK,
    brandFill: TERMUL_BLUE.fill,
    // Disabled 1.52:1 away from muted ink (was 1.33:1), 3.15:1 on recessed.
    disabledMix: 0.6,
    tokens: {
      ...TERMUL_LIGHT_BRAND_TOKENS,
      /** One step above the hover wash because animate-pulse dips to 50%. */
      '--skeleton': `${INK}17`,
      '--elevation-2xs': S_DEFAULT,
      '--elevation-xs': S_DEFAULT,
      '--elevation-sm': S_DEFAULT,
      '--elevation-md': S_LARGE,
      '--elevation-lg': S_LARGE,
      '--elevation-xl': S_EXTRA_LARGE,
      '--elevation-2xl': S_EXTRA_LARGE,
      '--elevation-pill': S_LARGE,
      '--elevation-panel': S_EXTRA_LARGE,
      '--elevation-menu': S_EXTRA_LARGE,
      /** The composer is white on the white chat panel: lift it as a tactile card. */
      '--composer-shadow': S_CARD,
      /** Prompt panels replace the composer, so they take the same lift. */
      '--prompt-panel-shadow': S_CARD,
      /** Secondary and outline buttons: white, a 1px ink ring at 8% and a 12% drop. */
      '--control-fill': CONTAINER,
      '--control-fill-hover': `color-mix(in oklab, ${CONTAINER}, ${INK} 4%)`,
      '--shadow-control': S_CONTROL,
      /** Rail and tool strip sit one step below the white main panel. */
      '--rail-ground': SHELL,
      /** Status rail floats over the chat: the control ring plus one menu-level drop. */
      '--rail-fill': CONTAINER,
      '--rail-edge': `${INK}14`,
      '--shadow-rail': `${S_CONTROL}, 0 4px 8px -4px ${INK}1a`,
      /** Active tab, segmented control, keycaps: white with the tactile control ring. */
      '--keycap-fill': CONTAINER,
      '--keycap-shadow': S_CONTROL,
      /** Active Rail row: white, raised off the gray rail with the same ring. */
      '--rail-keycap-fill': CONTAINER,
      '--rail-keycap-shadow': S_CONTROL
    }
  }
}

/** Neutral ramp for the default Troupe light theme. */
export const TERMUL_LIGHT_CHROME: ThemeChrome = termulLightChrome()
