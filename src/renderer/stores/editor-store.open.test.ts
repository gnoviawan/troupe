import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useEditorStore } from './editor-store'

vi.mock('@/lib/api', () => ({
  filesystemApi: { readFile: vi.fn(), writeFile: vi.fn() }
}))

import { filesystemApi } from '@/lib/api'

type ReadResult = Awaited<ReturnType<typeof filesystemApi.readFile>>

const path = '/project/file.ts'

function disk(content: string): ReadResult {
  return {
    success: true,
    data: { content, encoding: 'utf-8', size: content.length, modifiedAt: 1, contentHash: 'hash' }
  }
}

describe('opening a file twice before it loads', () => {
  let answers: ((result: ReadResult) => void)[]

  beforeEach(() => {
    answers = []
    vi.mocked(filesystemApi.readFile).mockImplementation(
      () => new Promise((resolve) => answers.push(resolve))
    )
    useEditorStore.setState({ openFiles: new Map(), activeFilePath: null })
  })

  afterEach(() => {
    useEditorStore.setState({ openFiles: new Map(), activeFilePath: null })
  })

  it('keeps what was typed after the first read when the second one arrives', async () => {
    const { openFile, updateContent } = useEditorStore.getState()
    const first = openFile(path)
    const second = openFile(path)
    answers[0](disk('disk'))
    await first
    updateContent(path, 'typed')
    useEditorStore.setState({ activeFilePath: null })
    answers[1](disk('disk'))
    await second

    const file = useEditorStore.getState().openFiles.get(path)
    expect(file).toMatchObject({ content: 'typed', isDirty: true })
    expect(useEditorStore.getState().activeFilePath).toBe(path)
  })

  it('keeps a save that landed before the second read arrived', async () => {
    vi.mocked(filesystemApi.writeFile).mockResolvedValue({ success: true, data: undefined })
    const { openFile, updateContent, saveFile } = useEditorStore.getState()
    const first = openFile(path)
    const second = openFile(path)
    answers[0](disk('disk'))
    await first
    updateContent(path, 'saved')
    expect(await saveFile(path)).toBe(true)
    answers[1](disk('disk'))
    await second

    const file = useEditorStore.getState().openFiles.get(path)
    expect(file).toMatchObject({ content: 'saved', isDirty: false })
  })

  it('takes the second read when nothing was typed', async () => {
    const { openFile } = useEditorStore.getState()
    const first = openFile(path)
    const second = openFile(path)
    answers[0]({ success: false, error: 'binary', code: 'BINARY_FILE' } as ReadResult)
    await first
    answers[1](disk('text now'))
    await second

    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({ content: 'text now' })
  })
})
