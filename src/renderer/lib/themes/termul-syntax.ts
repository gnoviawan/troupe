import type { ThemeSyntaxOverrides } from './types'

/**
 * Troupe dark syntax, Vercel Geist style.
 *
 * Pink is a keyword. Green is a string. Purple is a function or type.
 * Indigo is a name being declared. Sky is a number, boolean or null.
 * Amber is a property or JSX attribute. Teal is a JSX tag. A name being
 * read stays on the foreground, so color only marks meaning. Comments
 * stay neutral gray.
 *
 * Each role keeps the same OKLCH hue as its light twin (within 13°), so
 * code reads the same in both themes. Indigo and sky stay at least 20°
 * off the UI blue.
 *
 * Each role clears WCAG AA (4.5:1) on Void `#08090a` and Carbon `#0f1011`.
 * Neighboring roles stay at least 15° apart in OKLCH hue.
 */
export const TERMUL_DARK_SYNTAX: ThemeSyntaxOverrides = {
  'syntax-comment': '#8f8f8f',
  'syntax-keyword': '#f75f8f',
  'syntax-string': '#62c073',
  'syntax-type': '#bf7af0',
  'syntax-constant': '#57c0e6',
  'syntax-primitive': '#57c0e6',
  'syntax-variable': '#ededed',
  'syntax-definition': '#8f9fff',
  'syntax-function': '#bf7af0',
  'syntax-property': '#ff990a',
  'syntax-operator': '#a1a1a1',
  'syntax-punctuation': '#a1a1a1',
  'syntax-tag': '#0ac7b4',
  'syntax-attribute': '#ff990a'
}

/**
 * Same hues as the dark palette at Geist's 900 step, for paper.
 * Each role clears WCAG AA on `#ffffff`, on the `muted` well and on the
 * red and green diff tints. A name being read is not set here: it falls
 * back to the theme ink (#171717).
 */
export const TERMUL_LIGHT_SYNTAX: ThemeSyntaxOverrides = {
  'syntax-comment': '#6b6b6b',
  'syntax-keyword': '#c41562',
  'syntax-string': '#107d32',
  'syntax-type': '#7820bc',
  'syntax-constant': '#007198',
  'syntax-primitive': '#007198',
  'syntax-definition': '#414fd2',
  'syntax-function': '#7820bc',
  'syntax-property': '#a84e00',
  'syntax-operator': '#4d4d4d',
  'syntax-punctuation': '#4d4d4d',
  'syntax-tag': '#067a6e',
  'syntax-attribute': '#a84e00'
}
