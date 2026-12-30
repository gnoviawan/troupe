import { act, render } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useKeepComposerFocusAcrossLayouts } from './use-keep-composer-focus'

function Host(): null {
  useKeepComposerFocusAcrossLayouts()
  return null
}

function addComposer(text: string): HTMLElement {
  const editor = document.createElement('div')
  editor.setAttribute('data-composer-editor', 'true')
  editor.setAttribute('contenteditable', 'true')
  editor.tabIndex = 0
  editor.textContent = text
  document.body.appendChild(editor)
  return editor
}

/** Resize, then let the frames after it run. */
function resizeAndSettle(): void {
  act(() => {
    window.dispatchEvent(new Event('resize'))
    vi.advanceTimersByTime(100)
  })
}

describe('useKeepComposerFocusAcrossLayouts (#2476)', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
    document.body.innerHTML = ''
  })

  it('puts focus back in the composer a layout switch remounted, caret at the end', () => {
    render(<Host />)
    const before = addComposer('half typed draft')
    before.focus()
    act(() => {
      window.dispatchEvent(new Event('resize'))
      // The phone layout replaces the editor: focus falls to the body.
      before.remove()
    })
    const after = addComposer('half typed draft')
    resizeAndSettle()
    expect(document.activeElement).toBe(after)
    const range = window.getSelection()?.getRangeAt(0)
    expect(range?.collapsed).toBe(true)
    expect(range?.startContainer).toBe(after)
    expect(range?.startOffset).toBe(after.childNodes.length)
  })

  it('leaves focus alone when the composer did not have it', () => {
    render(<Host />)
    const before = addComposer('draft')
    const other = document.createElement('button')
    document.body.appendChild(other)
    other.focus()
    act(() => {
      window.dispatchEvent(new Event('resize'))
      before.remove()
    })
    addComposer('draft')
    resizeAndSettle()
    expect(document.activeElement).toBe(other)
  })

  it('does not steal focus the user moved elsewhere during the resize', () => {
    render(<Host />)
    const before = addComposer('draft')
    before.focus()
    const other = document.createElement('button')
    document.body.appendChild(other)
    act(() => {
      window.dispatchEvent(new Event('resize'))
      before.remove()
      other.focus()
    })
    addComposer('draft')
    resizeAndSettle()
    expect(document.activeElement).toBe(other)
  })

  it('does not take focus the user moved while the new composer was not editable yet', () => {
    render(<Host />)
    const before = addComposer('draft')
    before.focus()
    act(() => {
      window.dispatchEvent(new Event('resize'))
      before.remove()
    })
    const after = addComposer('draft')
    after.removeAttribute('contenteditable')
    const other = document.createElement('button')
    document.body.appendChild(other)
    act(() => {
      // One frame: the editor is not editable, so restoration waits.
      vi.advanceTimersByTime(16)
      other.focus()
      after.setAttribute('contenteditable', 'true')
    })
    resizeAndSettle()
    expect(document.activeElement).toBe(other)
  })

  it('does nothing when the resize kept the same editor', () => {
    render(<Host />)
    const editor = addComposer('draft')
    editor.focus()
    const focus = vi.spyOn(editor, 'focus')
    resizeAndSettle()
    expect(document.activeElement).toBe(editor)
    expect(focus).not.toHaveBeenCalled()
  })
})
