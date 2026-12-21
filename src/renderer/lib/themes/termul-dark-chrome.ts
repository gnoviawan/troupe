import { hexToOklch, oklchToHex } from './color-utils'
import type { DerivedSurfaces } from './derive-surfaces'
import { TERMUL_BLUE, TERMUL_DARK_BRAND_TOKENS } from './termul-brand'
import type { ThemeChrome } from './types'

/** Linear void. Page canvas. */
const VOID = '#08090a'
/** Linear carbon. Raised panels. */
const CARBON = '#0f1011'
/** Linear obsidian. Menus and hover. */
const OBSIDIAN = '#161718'
/**
 * Linear graphite. Its hue sits near 268, about 22° off void, so the border
 * keeps this lightness and void's hue instead of the raw hex.
 */
const GRAPHITE = '#23252a'
/** Linear bone. Primary copy. */
const BONE = '#e5e5e6'
/** Linear mist. Secondary labels. */
const MIST = '#d0d6e0'
/** Linear fog. Muted copy. */
const FOG = '#8a8f98'

/**
 * Dark elevation ladder. A black drop alone does not show on the void page, so
 * each level carries a 1px light edge (6% at E1 up to 14% at E3) and a denser
 * drop for depth. The 2xs/xs, pill, panel and menu shadows keep their defaults.
 */
const DARK_ELEVATION = {
  '--elevation-sm': '0 0 0 1px #ffffff0f, 0 1px 2px #00000080',
  '--elevation-md': '0 0 0 1px #ffffff17, 0 4px 12px #0000008c',
  '--elevation-lg': '0 0 0 1px #ffffff1a, 0 8px 20px #00000099',
  '--elevation-xl': '0 0 0 1px #ffffff1f, 0 16px 32px #000000a6',
  '--elevation-2xl': '0 0 0 1px #ffffff24, 0 24px 48px #000000b3'
} as const

/** Same hue and chroma as `sourceHex`, at `lightness`. */
function holdHue(sourceHex: string, lightness: number): string {
  const source = hexToOklch(sourceHex)
  return oklchToHex({ l: lightness, c: source.c, h: source.h })
}

function termulDarkChrome(): ThemeChrome {
  const obsidianL = hexToOklch(OBSIDIAN).l
  const graphiteL = hexToOklch(GRAPHITE).l
  return {
    background: VOID,
    card: CARBON,
    elevated: OBSIDIAN,
    muted: holdHue(VOID, (obsidianL + graphiteL) / 2),
    border: holdHue(VOID, graphiteL),
    foreground: BONE,
    secondaryForeground: MIST,
    mutedForeground: FOG,
    brandFill: TERMUL_BLUE.fill,
    // Fog (muted) and the default disabled ink were 1.18:1 apart; this puts
    // disabled at 1.67:1 below it and 3.08:1 on muted.
    disabledMix: 0.6,
    tokens: { ...TERMUL_DARK_BRAND_TOKENS, ...DARK_ELEVATION }
  }
}

/** Neutral ramp for the default Troupe dark theme. */
export const TERMUL_DARK_CHROME: ThemeChrome = termulDarkChrome()

/** Map the explicit ramp onto the shared surface slots. */
export function surfacesFromChrome(chrome: ThemeChrome): DerivedSurfaces {
  return {
    card: chrome.card,
    secondary: chrome.secondary ?? chrome.elevated,
    muted: chrome.muted,
    border: chrome.border,
    sidebar: chrome.sidebar ?? chrome.elevated
  }
}
