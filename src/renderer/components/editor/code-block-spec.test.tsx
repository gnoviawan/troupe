import { BlockNoteEditor } from '@blocknote/core'
import { act, fireEvent, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { markdownEditorSchema } from '@/hooks/use-blocknote'
import { applyColorTheme } from '@/lib/themes/apply-color-theme'

const { copyText } = vi.hoisted(() => ({ copyText: vi.fn(async () => true) }))
vi.mock('@/lib/copy-text', () => ({ copyText }))

const host = document.createElement('div')

afterEach(() => host.remove())

async function mount(
  language: string,
  content: string
): Promise<typeof markdownEditorSchema.BlockNoteEditor> {
  document.body.append(host)
  const editor = BlockNoteEditor.create({
    schema: markdownEditorSchema,
    initialContent: [{ type: 'codeBlock', props: { language }, content }]
  })
  await act(async () => editor.mount(host))
  return editor
}

describe('codeBlockSpec', () => {
  it.each([
    'ts',
    'bash',
    'toml',
    'typescript'
  ])('names the language as written: %s', async (word) => {
    const editor = await mount(word, 'x')
    const menu = host.querySelector('select')
    expect(menu?.selectedOptions[0]?.text).toBe(word)
    expect(editor.document[0].props.language).toBe(word)
    await act(async () => editor.unmount())
  })

  it('colours the code from the app theme, light or dark', async () => {
    const editor = await mount('typescript', 'const a = 1')
    const keyword = await waitFor(() => {
      const token = [...host.querySelectorAll<HTMLElement>('.shiki')].find((el) =>
        el.textContent?.startsWith('const')
      )
      if (!token) throw new Error('not highlighted yet')
      return token
    })
    expect(keyword.getAttribute('style')).toContain('var(--syntax-keyword)')
    applyColorTheme('termul-light')
    const light = document.documentElement.style.getPropertyValue('--syntax-keyword')
    applyColorTheme('termul')
    expect(document.documentElement.style.getPropertyValue('--syntax-keyword')).not.toBe(light)
    await act(async () => editor.unmount())
  })

  it('keeps the keys pressed on Copy out of the document', async () => {
    const editor = await mount('ts', 'const a = 1')
    const before = JSON.stringify(editor.document)
    const copy = await waitFor(() => {
      const button = host.querySelector('button[aria-label="Copy"]')
      if (!button) throw new Error('no Copy button')
      return button
    })
    for (const key of ['Enter', 'Backspace', 'Delete']) {
      expect(fireEvent.keyDown(copy, { key, code: key })).toBe(true)
    }
    expect(JSON.stringify(editor.document)).toBe(before)
    await act(async () => editor.unmount())
  })

  it('copies the code as it reads now and leaves the document alone', async () => {
    const editor = await mount('typescript', 'const a = 1')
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
