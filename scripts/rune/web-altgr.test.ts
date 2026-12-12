import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, test } from 'vitest'

// The Rune web page's AltGr text bridge (issue #2785), taken out of
// apps/rune/crates/web/index.html between its markers and run against fake key events.
const html = readFileSync(
  fileURLToPath(new URL('../../apps/rune/crates/web/index.html', import.meta.url)),
  'utf8'
)
const found = html.match(/\/\/ BEGIN altGrTextBridge\n([\s\S]*?)\/\/ END altGrTextBridge/)?.[1]
if (!found) throw new Error('altGrTextBridge markers missing from index.html')

type Key = {
  key: string
  code: string
  ctrlKey?: boolean
  altKey?: boolean
  metaKey?: boolean
  shiftKey?: boolean
  altGraph?: boolean
  isComposing?: boolean
  keyCode?: number
}
type Listener = (event: unknown) => void

const { altGrText, installAltGrTextBridge } = new Function(
  `${found}\nreturn { altGrText, installAltGrTextBridge }`
)() as {
  altGrText: (event: unknown) => string
  installAltGrTextBridge: (doc: unknown, ctor: unknown) => () => void
}

/** A keydown as a browser on Windows reports it: AltGr is Ctrl+Alt. */
function keydown(k: Key, target: unknown = null) {
  const event = {
    ...k,
    ctrlKey: k.ctrlKey ?? false,
    altKey: k.altKey ?? false,
    metaKey: k.metaKey ?? false,
    shiftKey: k.shiftKey ?? false,
    isComposing: k.isComposing ?? false,
    keyCode: k.keyCode ?? 0,
    location: 0,
    repeat: false,
    target,
    stopped: false,
    prevented: false,
    getModifierState: (name: string) => name === 'AltGraph' && !!k.altGraph,
    stopImmediatePropagation() {
      event.stopped = true
    },
    preventDefault() {
      event.prevented = true
    }
  }
  return event
}

const altGr = (key: string, code: string, altGraph = true) =>
  keydown({ key, code, ctrlKey: true, altKey: true, altGraph })

describe('Rune web AltGr text', () => {
  test('AltGr characters type as text', () => {
    expect(altGrText(altGr('@', 'KeyQ'))).toBe('@')
    expect(altGrText(altGr('{', 'Digit7'))).toBe('{')
    expect(altGrText(altGr('ą', 'KeyA'))).toBe('ą')
    expect(altGrText(altGr('€', 'KeyE'))).toBe('€')
  })

  test('without the AltGraph flag, a symbol the US key does not type is still text', () => {
    expect(altGrText(altGr('@', 'KeyQ', false))).toBe('@')
    expect(altGrText(altGr('\\', 'Minus', false))).toBe('\\')
    expect(altGrText(altGr('€', 'KeyE', false))).toBe('€')
  })

  test.each([
    ['Russian Ctrl+Alt+T', 'е', 'KeyT', false],
    ['Dvorak Ctrl+Alt+T', 't', 'KeyK', false],
    ['Colemak Ctrl+Alt+T', 't', 'KeyF', false],
    ['AZERTY Ctrl+Alt+A', 'a', 'KeyQ', false],
    ['Dvorak Ctrl+Shift+Alt+N', 'N', 'KeyL', false],
    ['Polish Ctrl+Alt+Z without AltGraph', 'ż', 'KeyZ', false],
    ['Dvorak Ctrl+Alt+T with AltGraph', 't', 'KeyK', true],
    ['US Ctrl+Shift+Alt+T with AltGraph', 'T', 'KeyT', true]
  ] as const)('%s stays a shortcut', (_name, key, code, altGraph) => {
    expect(altGrText(altGr(key, code, altGraph))).toBe('')
  })

  test('a real Ctrl+Alt chord stays a chord', () => {
    expect(altGrText(altGr('t', 'KeyT', false))).toBe('')
    expect(altGrText(altGr('T', 'KeyT', false))).toBe('')
    expect(altGrText(altGr('b', 'KeyB', false))).toBe('')
    expect(altGrText(altGr('[', 'BracketLeft', false))).toBe('')
    expect(altGrText(altGr('\u0001', 'KeyA'))).toBe('')
    expect(altGrText(altGr('\u0085', 'KeyA'))).toBe('')
    expect(altGrText(altGr('@', '', false))).toBe('')
    expect(altGrText(keydown({ key: 'a', code: 'KeyA', ctrlKey: true }))).toBe('')
    expect(
      altGrText(
        keydown({ key: 'ArrowUp', code: 'ArrowUp', ctrlKey: true, altKey: true, altGraph: true })
      )
    ).toBe('')
    expect(
      altGrText(
        keydown({
          key: '@',
          code: 'KeyQ',
          ctrlKey: true,
          altKey: true,
          metaKey: true,
          altGraph: true
        })
      )
    ).toBe('')
    expect(
      altGrText(
        keydown({
          key: '@',
          code: 'KeyQ',
          ctrlKey: true,
          altKey: true,
          altGraph: true,
          isComposing: true
        })
      )
    ).toBe('')
  })

  test('on the hidden text area the browser types it; on the canvas it is sent again without Ctrl and Alt', () => {
    const body = { tagName: 'BODY' }
    let listener: Listener = () => {}
    const doc = {
      body,
      addEventListener: (_name: string, fn: Listener, capture: boolean) => {
        expect(capture).toBe(true)
        listener = fn
      },
      removeEventListener: () => {}
    }
    class FakeKeyboardEvent {
      constructor(
        public type: string,
        public init: Record<string, unknown>
      ) {}
    }
    installAltGrTextBridge(doc, FakeKeyboardEvent)

    const textarea = { tagName: 'TEXTAREA', parentNode: body }
    const onTextarea = keydown(
      { key: 'ą', code: 'KeyA', ctrlKey: true, altKey: true, altGraph: true },
      textarea
    )
    listener(onTextarea)
    expect([onTextarea.stopped, onTextarea.prevented]).toEqual([true, false])

    const sent: FakeKeyboardEvent[] = []
    const canvas = { tagName: 'CANVAS', dispatchEvent: (e: FakeKeyboardEvent) => sent.push(e) }
    const onCanvas = keydown(
      { key: '@', code: 'KeyQ', ctrlKey: true, altKey: true, altGraph: true },
      canvas
    )
    listener(onCanvas)
    expect([onCanvas.stopped, onCanvas.prevented]).toEqual([true, true])
    expect(
      sent.map((e) => [e.type, e.init.key, e.init.code, e.init.ctrlKey, e.init.altKey])
    ).toEqual([['keydown', '@', 'KeyQ', undefined, undefined]])

    // A chord, and a text area outside Rune's own, are left alone.
    const chord = keydown({ key: 'a', code: 'KeyA', ctrlKey: true, altKey: true }, canvas)
    listener(chord)
    const other = keydown(
      { key: '@', code: 'KeyQ', ctrlKey: true, altKey: true, altGraph: true },
      { tagName: 'TEXTAREA', parentNode: {} }
    )
    listener(other)
    expect([chord.stopped, other.stopped, sent.length]).toEqual([false, false, 1])
  })
})
