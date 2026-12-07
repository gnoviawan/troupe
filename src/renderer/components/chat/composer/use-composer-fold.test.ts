import { describe, expect, it } from 'vitest'
import {
  COMPOSER_FOLD_MAX_HEIGHT,
  composerFoldGeometry,
  isComposerExpanded,
  shouldFoldOnFocusLeave
} from './use-composer-fold'

describe('composerFoldGeometry', () => {
  const groups = { leftGroupW: 120, rightGroupW: 150 }

  it('rests on one 48px row with the editor between the toolbar groups', () => {
    expect(composerFoldGeometry({ expanded: false, editorH: 26, ...groups })).toEqual({
      bodyH: 48,
      left: 8 + 120 + 6,
      right: 8 + 150 + 6,
      bottom: 11
    })
  })

  it('opens with the editor above the toolbar, which keeps its place', () => {
    const rest = composerFoldGeometry({ expanded: false, editorH: 26, ...groups })
    const open = composerFoldGeometry({ expanded: true, editorH: 26, ...groups })
    expect(open).toEqual({ bodyH: 16 + 26 + 50, left: 18, right: 14, bottom: 50 })
    // The toolbar is laid out from the body's bottom, so it never moves: the
    // editor's bottom inset clears the toolbar in both states.
    expect(open.bottom).toBeGreaterThan(rest.bottom)
  })

  it('grows with the editor up to six lines (136.5px), then stops', () => {
    expect(COMPOSER_FOLD_MAX_HEIGHT).toBe(136.5)
    const three = composerFoldGeometry({ expanded: true, editorH: 22.75 * 3, ...groups })
    expect(three.bodyH).toBeCloseTo(16 + 68.25 + 50)
    const ten = composerFoldGeometry({ expanded: true, editorH: 22.75 * 10, ...groups })
    expect(ten.bodyH).toBe(16 + 136.5 + 50)
  })

  it('never goes below one line', () => {
    expect(composerFoldGeometry({ expanded: true, editorH: 0, ...groups }).bodyH).toBe(16 + 26 + 50)
  })
})

describe('isComposerExpanded', () => {
  it('is always open while the fold is off', () => {
    expect(isComposerExpanded({ enabled: false, open: false, hasContent: false })).toBe(true)
  })

  it('opens on focus or with a draft', () => {
    expect(isComposerExpanded({ enabled: true, open: false, hasContent: false })).toBe(false)
    expect(isComposerExpanded({ enabled: true, open: true, hasContent: false })).toBe(true)
    expect(isComposerExpanded({ enabled: true, open: false, hasContent: true })).toBe(true)
  })
})

describe('shouldFoldOnFocusLeave', () => {
  const away = { hasContent: false, focusInside: false, focusInPopup: false, windowFocused: true }

  it('folds an empty composer when focus goes elsewhere in the app', () => {
    expect(shouldFoldOnFocusLeave(away)).toBe(true)
  })

  it('keeps a draft open', () => {
    expect(shouldFoldOnFocusLeave({ ...away, hasContent: true })).toBe(false)
  })

  it('stays open while focus is in the composer or one of its menus', () => {
    expect(shouldFoldOnFocusLeave({ ...away, focusInside: true })).toBe(false)
    expect(shouldFoldOnFocusLeave({ ...away, focusInPopup: true })).toBe(false)
  })

  it('does not fold when the window loses focus (switching apps)', () => {
    expect(shouldFoldOnFocusLeave({ ...away, windowFocused: false })).toBe(false)
  })
})
