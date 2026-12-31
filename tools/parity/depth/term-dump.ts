/**
 * What an `@xterm/headless` terminal holds, as the Rune terminal's tests read it.
 *
 * A dump line lists its cells up to the last one that is not a blank default
 * cell. A cell is `[chars, width, fg, bg, flags]`: `chars` is empty for a blank
 * cell or the right half of a wide one, a colour is `"d"` (default), a palette
 * index, or `"#rrggbb"`, and `flags` is a bit set in `FLAGS` order.
 */

import xterm from '@xterm/headless'

export const { Terminal } = xterm

type Color = 'd' | number | string
type Cell = [string, number, Color, Color, number]

interface XtermCell {
  getChars(): string
  getWidth(): number
  isFgDefault(): boolean
  isBgDefault(): boolean
  isFgRGB(): boolean
  isBgRGB(): boolean
  getFgColor(): number
  getBgColor(): number
  [flag: string]: unknown
}

const FLAGS = [
  'isBold',
  'isDim',
  'isItalic',
  'isUnderline',
  'isBlink',
  'isInverse',
  'isInvisible',
  'isStrikethrough',
  'isOverline'
] as const

export const OPTIONS = {
  scrollback: 10000,
  tabStopWidth: 4,
  convertEol: false,
  allowProposedApi: true
}

function color(isDefault: boolean, isRgb: boolean, value: number): Color {
  if (isDefault) return 'd'
  if (isRgb) return `#${value.toString(16).padStart(6, '0')}`
  return value
}

function cell(c: XtermCell): Cell {
  let flags = 0
  FLAGS.forEach((name, bit) => {
    if ((c[name] as () => number)()) flags |= 1 << bit
  })
  return [
    c.getChars(),
    c.getWidth(),
    color(c.isFgDefault(), c.isFgRGB(), c.getFgColor()),
    color(c.isBgDefault(), c.isBgRGB(), c.getBgColor()),
    flags
  ]
}

function blank(c: Cell): boolean {
  return c[0] === '' && c[1] === 1 && c[2] === 'd' && c[3] === 'd' && c[4] === 0
}

export function dump(term: any, offset: number) {
  const buffer = term.buffer.active
  const lines = []
  for (let y = 0; y < buffer.length; y++) {
    const line = buffer.getLine(y)
    const cells: Cell[] = []
    for (let x = 0; x < term.cols; x++) cells.push(cell(line.getCell(x)))
    while (cells.length > 0 && blank(cells[cells.length - 1])) cells.pop()
    lines.push({ wrapped: line.isWrapped, cells })
  }
  const core = term._core.coreService
  return {
    offset,
    buffer: buffer.type,
    cursor: [buffer.cursorX, buffer.cursorY],
    cursorHidden: core.isCursorHidden,
    cursorStyle: core.decPrivateModes.cursorStyle ?? null,
    cursorBlink: core.decPrivateModes.cursorBlink ?? null,
    modes: term.modes,
    lines
  }
}
