import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DEFAULT_APP_SETTINGS } from '@/types/settings'
import { useAppSettingsStore } from './app-settings-store'
import { useEditorStore } from './editor-store'

vi.mock('@/lib/api', () => ({
  filesystemApi: {
    readFile: vi.fn(),
    writeFile: vi.fn()
  }
}))

vi.mock('@/lib/editor-content-flush', () => ({
  flushEditorContent: vi.fn()
}))

import { filesystemApi } from '@/lib/api'
import { cancelAllAutoSaves } from '@/lib/editor-auto-save'
import { flushEditorContent } from '@/lib/editor-content-flush'

const path = '/project/file.ts'

function seedOpenFile(): void {
  useEditorStore.setState({
    openFiles: new Map([
      [
        path,
        {
          filePath: path,
          content: 'original',
          kind: 'text',
          originalContent: 'original',
          isDirty: false,
          language: 'typescript',
          lastModified: 0,
          viewMode: 'code',
          cursorPosition: { line: 1, col: 1 },
          scrollTop: 0,
          operationStatus: 'idle'
        }
      ]
    ]),
    activeFilePath: path
  })
}

function setAutoSave(enabled: boolean, delayMs = 500): void {
  useAppSettingsStore.setState({
    settings: { ...DEFAULT_APP_SETTINGS, editorAutoSave: enabled, editorAutoSaveDelayMs: delayMs },
    isLoaded: true
  })
}

describe('editor-store auto-save wiring (GH-539)', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.mocked(flushEditorContent).mockReset()
    vi.mocked(flushEditorContent).mockResolvedValue(undefined)
    vi.mocked(filesystemApi.writeFile).mockReset()
    vi.mocked(filesystemApi.writeFile).mockResolvedValue({ success: true, data: undefined })
    seedOpenFile()
  })

  afterEach(() => {
    cancelAllAutoSaves()
    useEditorStore.setState({ openFiles: new Map(), activeFilePath: null })
    setAutoSave(false)
    vi.useRealTimers()
  })

  it('saves automatically after edits pause for the configured delay', async () => {
    setAutoSave(true, 500)

    useEditorStore.getState().updateContent(path, 'edited')
    expect(useEditorStore.getState().openFiles.get(path)?.isDirty).toBe(true)

    await vi.advanceTimersByTimeAsync(499)
    expect(filesystemApi.writeFile).not.toHaveBeenCalled()

    await vi.advanceTimersByTimeAsync(1)
    expect(filesystemApi.writeFile).toHaveBeenCalledTimes(1)
    expect(filesystemApi.writeFile).toHaveBeenCalledWith(path, 'edited')
    expect(useEditorStore.getState().openFiles.get(path)?.isDirty).toBe(false)
  })

  it('shows what was saved in a file reopened while its save was on the way', async () => {
    setAutoSave(true, 500)
    let land: () => void = () => {}
    vi.mocked(filesystemApi.writeFile).mockReturnValue(
      new Promise((resolve) => {
        land = () => resolve({ success: true, data: undefined })
      })
    )
    const read = (content: string) =>
      vi.mocked(filesystemApi.readFile).mockResolvedValue({
        success: true,
        data: { content, modifiedAt: 1, size: content.length, encoding: 'utf-8' }
      } as never)
    useEditorStore.getState().updateContent(path, 'edited')
    await vi.advanceTimersByTimeAsync(500)
    expect(filesystemApi.writeFile).toHaveBeenCalledTimes(1)

    useEditorStore.getState().closeFile(path)
    read('original')
    await useEditorStore.getState().openFile(path)
    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({ content: 'original' })

    vi.mocked(filesystemApi.readFile).mockClear()
    land()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({
      content: 'edited',
      isDirty: false
    })
    expect(filesystemApi.writeFile).toHaveBeenCalledTimes(1)
    expect(filesystemApi.readFile).not.toHaveBeenCalled()
  })

  it.each([
    ['original', 'edited'],
    ['edited', 'edited'],
    ['changed by another program', 'changed by another program']
  ])('a file read as "%s" while the earlier save lands shows "%s"', async (disk, shown) => {
    for (const savedFirst of [true, false]) {
      vi.mocked(filesystemApi.writeFile).mockReset()
      setAutoSave(true, 500)
      seedOpenFile()
      let land: () => void = () => {}
      vi.mocked(filesystemApi.writeFile).mockReturnValue(
        new Promise((resolve) => {
          land = () => resolve({ success: true, data: undefined })
        })
      )
      useEditorStore.getState().updateContent(path, 'edited')
      await vi.advanceTimersByTimeAsync(500)
      useEditorStore.getState().closeFile(path)

      let answer: () => void = () => {}
      vi.mocked(filesystemApi.readFile).mockReturnValue(
        new Promise((resolve) => {
          answer = () => resolve({ success: true, data: { content: disk, modifiedAt: 1 } } as never)
        })
      )
      const opened = useEditorStore.getState().openFile(path)
      for (const step of savedFirst ? [land, answer] : [answer, land]) {
        step()
        await vi.advanceTimersByTimeAsync(10)
      }
      await opened
      expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({
        content: shown,
        isDirty: false
      })
    }
  })

  it('keeps what is being typed in a reopened file when the earlier save lands', async () => {
    setAutoSave(true, 500)
    let land: () => void = () => {}
    vi.mocked(filesystemApi.writeFile).mockReturnValue(
      new Promise((resolve) => {
        land = () => resolve({ success: true, data: undefined })
      })
    )
    useEditorStore.getState().updateContent(path, 'edited')
    await vi.advanceTimersByTimeAsync(500)
    seedOpenFile()
    setAutoSave(false)
    // The mounted editor hands its text to the store a moment after the keys.
    vi.mocked(flushEditorContent).mockImplementation(async () => {
      useEditorStore.getState().updateContent(path, 'original and more')
    })
    land()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({
      content: 'original and more',
      isDirty: true
    })
  })

  it('keeps a reopened file as it is when its editor cannot hand over its text', async () => {
    setAutoSave(true, 500)
    let land: () => void = () => {}
    vi.mocked(filesystemApi.writeFile).mockReturnValue(
      new Promise((resolve) => {
        land = () => resolve({ success: true, data: undefined })
      })
    )
    useEditorStore.getState().updateContent(path, 'edited')
    await vi.advanceTimersByTimeAsync(500)
    seedOpenFile()
    setAutoSave(false)
    vi.mocked(flushEditorContent).mockRejectedValue(new Error('not ready'))
    land()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({
      content: 'original',
      isDirty: true
    })
  })

  it('leaves an unresolved draft of a reopened file alone when the earlier save lands', async () => {
    setAutoSave(true, 500)
    let land: () => void = () => {}
    vi.mocked(filesystemApi.writeFile).mockReturnValue(
      new Promise((resolve) => {
        land = () => resolve({ success: true, data: undefined })
      })
    )
    useEditorStore.getState().updateContent(path, 'edited')
    await vi.advanceTimersByTimeAsync(500)
    seedOpenFile()
    const draftConflict = { draftContent: 'draft', draftSavedAt: 1 }
    useEditorStore.setState((state) => {
      const file = state.openFiles.get(path)
      return { openFiles: new Map(state.openFiles).set(path, { ...file, draftConflict } as never) }
    })
    vi.mocked(filesystemApi.readFile).mockClear()
    land()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(useEditorStore.getState().openFiles.get(path)).toMatchObject({
      content: 'original',
      draftConflict
    })
    expect(filesystemApi.readFile).not.toHaveBeenCalled()
  })

  it('does not auto-save when the setting is disabled', async () => {
    setAutoSave(false)

    useEditorStore.getState().updateContent(path, 'edited')
    await vi.advanceTimersByTimeAsync(60_000)

    expect(filesystemApi.writeFile).not.toHaveBeenCalled()
    expect(useEditorStore.getState().openFiles.get(path)?.isDirty).toBe(true)
  })

  it('cancels the pending save when the buffer returns to the original content', async () => {
    setAutoSave(true, 500)

    useEditorStore.getState().updateContent(path, 'edited')
    useEditorStore.getState().updateContent(path, 'original')

    await vi.advanceTimersByTimeAsync(10_000)
    expect(filesystemApi.writeFile).not.toHaveBeenCalled()
  })

  it('cancels the pending save when the file is closed before the delay elapses', async () => {
    setAutoSave(true, 500)

    useEditorStore.getState().updateContent(path, 'edited')
    useEditorStore.getState().closeFile(path)

    await vi.advanceTimersByTimeAsync(10_000)
    expect(filesystemApi.writeFile).not.toHaveBeenCalled()
  })

  it('keeps the manual save path intact (saveFile still honors dirty state)', async () => {
    setAutoSave(true, 500)
    useEditorStore.getState().updateContent(path, 'edited')

    const saved = await useEditorStore.getState().saveFile(path)

    expect(saved).toBe(true)
    expect(filesystemApi.writeFile).toHaveBeenCalledWith(path, 'edited')
  })
})
