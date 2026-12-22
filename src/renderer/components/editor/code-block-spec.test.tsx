import { BlockNoteEditor } from '@blocknote/core'
import { act, fireEvent, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { markdownEditorSchema } from '@/hooks/use-blocknote'

const { copyText } = vi.hoisted(() => ({ copyText: vi.fn(async () => true) }))
vi.mock('@/lib/copy-text', () => ({ copyText }))

const host = document.createElement('div')

afterEach(() => host.remove())

describe('codeBlockSpec', () => {
  it('copies the code as it reads now and leaves the document alone', async () => {
    document.body.append(host)
    const editor = BlockNoteEditor.create({
      schema: markdownEditorSchema,
      initialContent: [
        { type: 'codeBlock', props: { language: 'typescript' }, content: 'const a = 1' }
      ]
    })
    await act(async () => editor.mount(host))
    const copy = await waitFor(() => {
      const button = host.querySelector<HTMLButtonElement>('button[aria-label="Copy"]')
      if (!button) throw new Error('no Copy button')
      return button
    })

    await act(async () => {
      editor.updateBlock(editor.document[0], { content: 'const b = 2' })
    })
    const before = JSON.stringify(editor.document)
    await act(async () => {
      fireEvent.click(host.querySelector('button[aria-label="Copy"]') ?? copy)
    })

    expect(copyText).toHaveBeenCalledWith('const b = 2')
    await waitFor(() => expect(host.querySelector('button[aria-label="Copied"]')).toBeTruthy())
    expect(JSON.stringify(editor.document)).toBe(before)
    await act(async () => editor.unmount())
  })
})
