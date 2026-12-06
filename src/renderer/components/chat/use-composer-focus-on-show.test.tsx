import { renderHook, render as renderUi } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ChatComposerEditor } from './composer/ChatComposerEditor'
import { useComposerFocusOnShow } from './use-composer-focus-on-show'

interface ShowProps {
  sessionId: string
  visible: boolean
  activePane: boolean
  enabled: boolean
}

const SHOWN: ShowProps = { sessionId: 'sess-1', visible: true, activePane: true, enabled: true }

/** A chat panel root holding a composer editor, the way AgentChatPanel renders it. */
function mountChat(sessionId: string, editable = true): HTMLElement {
  const root = document.createElement('div')
  root.dataset.chatSession = sessionId
  const editor = document.createElement('div')
  editor.dataset.composerEditor = 'true'
  editor.setAttribute('contenteditable', editable ? 'true' : 'false')
  // jsdom only focuses elements with a tab index.
  editor.tabIndex = -1
  root.append(editor)
  document.body.append(root)
  return editor
}

function nextFrame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()))
}

function render(props: ShowProps) {
  return renderHook((p: ShowProps) => useComposerFocusOnShow(p), { initialProps: props })
}

afterEach(() => {
  document.body.replaceChildren()
})

/** AgentChatPanel's root around the real composer editor ChatInputBar renders. */
function ChatPanel({ disabled }: { disabled: boolean }) {
  useComposerFocusOnShow(SHOWN)
  return (
    <div data-chat-session="sess-1">
      <ChatComposerEditor value="" onValueChange={() => {}} disabled={disabled} />
    </div>
  )
}

describe('useComposerFocusOnShow (#2379)', () => {
  it('finds the real chat composer editor, once it turns editable', async () => {
    const button = document.createElement('button')
    document.body.append(button)
    button.focus()
    const { container, rerender } = renderUi(<ChatPanel disabled />)
    await nextFrame()
    expect(document.activeElement).toBe(button)

    rerender(<ChatPanel disabled={false} />)
    const editor = container.querySelector('[data-composer-editor="true"]')
    await vi.waitFor(() => expect(editor?.contains(document.activeElement)).toBe(true))
  })

  it("focuses the chat's composer when it shows in the active pane", async () => {
    const editor = mountChat('sess-1')
    render(SHOWN)
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('focuses the composer when its tab turns visible', async () => {
    const editor = mountChat('sess-1')
    const { rerender } = render({ ...SHOWN, visible: false })
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)

    rerender(SHOWN)
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it("focuses only this chat's composer", async () => {
    const other = mountChat('sess-2')
    const editor = mountChat('sess-1')
    render(SHOWN)
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
    expect(document.activeElement).not.toBe(other)
  })

  it('waits for a composer that is still read-only', async () => {
    const editor = mountChat('sess-1', false)
    render(SHOWN)
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)

    editor.setAttribute('contenteditable', 'true')
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('waits for a chat that takes longer than a second to restore', async () => {
    const editor = mountChat('sess-1', false)
    render(SHOWN)
    // Past the default ~1 s wait (60 frames) of focusComposerWhenReady.
    await new Promise((resolve) => setTimeout(resolve, 1500))
    expect(document.activeElement).not.toBe(editor)

    editor.setAttribute('contenteditable', 'true')
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('stops waiting once the user presses a key or a pointer button', async () => {
    for (const press of [
      () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' })),
      () => window.dispatchEvent(new PointerEvent('pointerdown'))
    ]) {
      const editor = mountChat('sess-1', false)
      const { unmount } = render(SHOWN)
      await nextFrame()
      press()
      editor.setAttribute('contenteditable', 'true')
      await nextFrame()
      await nextFrame()
      expect(document.activeElement).not.toBe(editor)
      unmount()
      document.body.replaceChildren()
    }
  })

  it('does not focus a restoring chat whose pane stopped being active while it waited', async () => {
    const editor = mountChat('sess-1', false)
    const { rerender } = render(SHOWN)
    await nextFrame()
    rerender({ ...SHOWN, activePane: false })
    editor.setAttribute('contenteditable', 'true')
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })

  it('follows the panel when its launch placeholder becomes the session', async () => {
    const editor = mountChat('launch-1', false)
    const root = editor.parentElement as HTMLElement
    const { rerender } = render({ ...SHOWN, sessionId: 'launch-1' })
    await nextFrame()
    // remapAgentChatSession keeps the panel mounted and swaps its session id.
    root.dataset.chatSession = 'sess-1'
    rerender({ ...SHOWN, sessionId: 'sess-1' })
    editor.setAttribute('contenteditable', 'true')
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('takes focus from a checkbox or a button elsewhere, which take no typing', async () => {
    for (const make of [
      () => Object.assign(document.createElement('input'), { type: 'checkbox' }),
      () => document.createElement('button')
    ]) {
      const other = make()
      document.body.append(other)
      other.focus()
      const editor = mountChat('sess-1')
      const { unmount } = render(SHOWN)
      await vi.waitFor(() => expect(document.activeElement).toBe(editor))
      unmount()
      document.body.replaceChildren()
    }
  })

  it('stays cancelled across a session remap after the user pressed a key', async () => {
    const editor = mountChat('launch-1', false)
    const root = editor.parentElement as HTMLElement
    const { rerender } = render({ ...SHOWN, sessionId: 'launch-1' })
    await nextFrame()
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }))
    root.dataset.chatSession = 'sess-1'
    rerender({ ...SHOWN, sessionId: 'sess-1' })
    editor.setAttribute('contenteditable', 'true')
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })

  it('does not refocus on a session remap once it focused the composer', async () => {
    const editor = mountChat('launch-1')
    const root = editor.parentElement as HTMLElement
    const { rerender } = render({ ...SHOWN, sessionId: 'launch-1' })
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
    const other = document.createElement('button')
    document.body.append(other)
    other.focus()
    root.dataset.chatSession = 'sess-1'
    rerender({ ...SHOWN, sessionId: 'sess-1' })
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).toBe(other)
  })

  it('starts each show unsettled, even one that began in an inactive pane', async () => {
    // A first show settles (focus lands), then the chat hides and shows again in an inactive
    // pane. When that pane turns active and the placeholder becomes its session, the wait
    // resumes as it would for a chat that never showed before.
    const editor = mountChat('launch-1')
    const root = editor.parentElement as HTMLElement
    const { rerender } = render({ ...SHOWN, sessionId: 'launch-1' })
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
    const other = document.createElement('button')
    document.body.append(other)
    other.focus()
    rerender({ ...SHOWN, sessionId: 'launch-1', visible: false })
    rerender({ ...SHOWN, sessionId: 'launch-1', activePane: false })
    rerender({ ...SHOWN, sessionId: 'launch-1' })
    root.dataset.chatSession = 'sess-1'
    rerender({ ...SHOWN, sessionId: 'sess-1' })
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('asks again when the chat shows again after a cancelled wait', async () => {
    const editor = mountChat('sess-1', false)
    const { rerender } = render(SHOWN)
    await nextFrame()
    window.dispatchEvent(new PointerEvent('pointerdown'))
    rerender({ ...SHOWN, visible: false })
    editor.setAttribute('contenteditable', 'true')
    rerender(SHOWN)
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('leaves focus alone in a pane that is not active', async () => {
    const editor = mountChat('sess-1')
    render({ ...SHOWN, activePane: false })
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })

  it('does not focus when only the pane becomes active (a click in a visible chat)', async () => {
    const editor = mountChat('sess-1')
    const { rerender } = render({ ...SHOWN, activePane: false })
    await nextFrame()
    rerender(SHOWN)
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })

  it('does nothing on the mobile shell', async () => {
    const editor = mountChat('sess-1')
    render({ ...SHOWN, enabled: false })
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })

  it('does not take focus from a field the user is typing in', async () => {
    const field = document.createElement('input')
    document.body.append(field)
    field.focus()
    const editor = mountChat('sess-1')
    render(SHOWN)
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).toBe(field)
    expect(editor).not.toBe(document.activeElement)
  })

  it('takes focus from a field hidden with the tab the user left', async () => {
    const leftTab = document.createElement('div')
    const field = document.createElement('textarea')
    leftTab.append(field)
    document.body.append(leftTab)
    field.focus()
    leftTab.style.visibility = 'hidden'
    const editor = mountChat('sess-1')
    render(SHOWN)
    await vi.waitFor(() => expect(document.activeElement).toBe(editor))
  })

  it('stops waiting once the tab is hidden again', async () => {
    const editor = mountChat('sess-1', false)
    const { rerender } = render(SHOWN)
    await nextFrame()
    rerender({ ...SHOWN, visible: false })
    editor.setAttribute('contenteditable', 'true')
    await nextFrame()
    await nextFrame()
    expect(document.activeElement).not.toBe(editor)
  })
})
