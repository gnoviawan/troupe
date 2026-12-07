import { afterEach, describe, expect, test } from 'bun:test'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { JSDOM } from 'jsdom'
import { escapeFocusName, observeEscapeFacts } from '../escape-dom'
import {
  ESCAPE_PROBE_KEY,
  type EscapeProbeRecord,
  escapeProbeOutcome,
  runEscapeProbe
} from '../escape-probe'
import { convertTraceJsonl, convertTraceJsonlFile, formatEscapeSummary } from '../states'

const FIXTURES_DIR = path.join(import.meta.dir, 'fixtures')
const scratch: string[] = []

afterEach(() => {
  for (const dir of scratch.splice(0)) rmSync(dir, { recursive: true, force: true })
})

function fixtureText(file: string): string {
  return readFileSync(path.join(FIXTURES_DIR, file), 'utf8')
}

/** The probe record a fixture row carries, by Bombadil state index. */
function recordAt(file: string, index: number): EscapeProbeRecord {
  for (const line of fixtureText(file).split('\n')) {
    if (!line.trim()) continue
    const row = JSON.parse(line) as {
      index: number
      metadata: { snapshots: Array<{ name: string; value: unknown }> }
    }
    if (row.index !== index) continue
    return row.metadata.snapshots.find((s) => s.name === 'escapeProbe')!.value as EscapeProbeRecord
  }
  throw new Error(`no row ${index} in ${file}`)
}

const REACT = 'react-escape-probes.trace.jsonl'
const RUNE = 'rune-escape-probes.trace.jsonl'

// Real records from receipts/q2-fix4/live1-react and live1-rune (head of this round).
describe('Escape observations from real probe records', () => {
  test('React: literal outcomes, presses, focus and elapsed per probe', () => {
    const { observations } = convertTraceJsonl(fixtureText(REACT), REACT)
    expect(
      observations.map((o) => [
        o.index,
        o.seq,
        o.dialog,
        o.outcome,
        o.reason,
        o.presses,
        o.focusTag
      ])
    ).toEqual([
      [16, 1, 'Color theme picker', 'closed', null, 1, 'input'],
      [79, 5, 'Shortcut Menu', 'open', null, 2, 'div'],
      [91, 6, 'Agent launcher', 'open', null, 1, 'body'],
      [330, 17, null, 'unrecorded', 'no-dialog', 0, null]
    ])
    // The recorder stopped on the first press, so the probe pressed again; the menu stayed.
    expect(observations[1]).toMatchObject({
      focusRole: 'button',
      focusName: 'Record Show or hide side panel shortcut',
      elapsedMs: [64, 2210],
      removed: [['recorder Record Show or hide side panel shortcut'], []]
    })
    expect(formatEscapeSummary(observations)).toBe(
      'escape: (no dialog) 0 closed/0 open/1 unrecorded; Agent launcher 0 closed/1 open/0 unrecorded; Color theme picker 1 closed/0 open/0 unrecorded; Shortcut Menu 0 closed/1 open/0 unrecorded'
    )
  })

  test('Rune: the Shortcut Menu closes, Preferences with canvas focus stays open', () => {
    const { observations, records } = convertTraceJsonl(fixtureText(RUNE), RUNE)
    expect(
      observations.map((o) => [o.index, o.dialog, o.outcome, o.presses, o.focusTag, o.elapsedMs])
    ).toEqual([
      [6, 'Shortcut Menu', 'closed', 1, 'canvas', [38]],
      [101, 'Preferences', 'open', 1, 'canvas', [2009]]
    ])
    // Escape outcomes are observations: the run has no Escape violation.
    expect(records.flatMap((r) => r.violations)).toEqual([])
  })

  test('a swap, a stack growth or a lower dialog closing is open (built from real records)', () => {
    const closed = recordAt(RUNE, 6)
    expect(escapeProbeOutcome(closed, 0).outcome).toBe('closed')
    const withAfter = (after: { stack: string[]; count: number }, base = closed) => {
      const record = structuredClone(base)
      Object.assign(record.presses[0]!.after, after)
      return record
    }
    // The menu was swapped for another dialog: its name is gone but the count did not drop.
    expect(escapeProbeOutcome(withAfter({ stack: ['Report a bug'], count: 1 }), 0).outcome).toBe(
      'open'
    )
    // A dialog opened over it.
    expect(
      escapeProbeOutcome(withAfter({ stack: ['Shortcut Menu', 'Discard changes?'], count: 2 }), 0)
        .outcome
    ).toBe('open')
    // A lower dialog closed and the target stayed.
    const stacked = structuredClone(closed)
    Object.assign(stacked, { stack: ['Preferences', 'Shortcut Menu'], count: 2 })
    Object.assign(stacked.presses[0]!.before, { stack: stacked.stack, count: 2 })
    expect(
      escapeProbeOutcome(withAfter({ stack: ['Shortcut Menu'], count: 1 }, stacked), 0)
    ).toEqual({
      outcome: 'open',
      reason: null
    })
    expect(escapeProbeOutcome(withAfter({ stack: ['Preferences'], count: 1 }, stacked), 0)).toEqual(
      {
        outcome: 'closed',
        reason: null
      }
    )
  })

  test('a missing, stale, mid-probe, budget-cut or undelivered record is unrecorded, never closed', () => {
    const closed = recordAt(RUNE, 6)
    expect(escapeProbeOutcome(null, 0)).toEqual({ outcome: 'unrecorded', reason: 'missing' })
    expect(escapeProbeOutcome(closed, 1)).toEqual({ outcome: 'unrecorded', reason: 'stale' })
    expect(escapeProbeOutcome({ ...closed, complete: false }, 0).reason).toBe('incomplete')
    const open = recordAt(RUNE, 101)
    expect(escapeProbeOutcome({ ...open, truncated: true }, 0).reason).toBe('truncated')
    const undelivered = structuredClone(closed)
    undelivered.presses[0]!.keyTarget = 'none'
    expect(escapeProbeOutcome(undelivered, 0).reason).toBe('undelivered')
  })

  test('a probe row carrying the previous probe record is stale and gets the dialog it ran on', () => {
    // Row 90 (a press, not a probe) still holds probe 5's record. Replay it as the record of the
    // probe at 91, as when that probe never published: it must not count as probe 5 again.
    const rows = fixtureText(REACT)
      .split('\n')
      .filter(Boolean)
      .map((line) => JSON.parse(line))
    const at = (index: number) => rows.find((row) => row.index === index)
    const stale = structuredClone(at(91))
    stale.metadata.snapshots = structuredClone(at(90).metadata.snapshots).map(
      (s: { name: string }) => (s.name === 'uiState' ? at(91).metadata.snapshots[0] : s)
    )
    const text = [at(78), at(79), at(90), stale].map((row) => JSON.stringify(row)).join('\n')
    const { observations, records } = convertTraceJsonl(text)
    expect(observations.map((o) => [o.index, o.seq, o.dialog, o.outcome, o.reason])).toEqual([
      [79, 5, 'Shortcut Menu', 'open', null],
      [91, null, 'Agent launcher', 'unrecorded', 'stale']
    ])
    expect(records.at(-1)!.escapeProbe).toBe(undefined)
    const missing = structuredClone(at(91))
    missing.metadata.snapshots = missing.metadata.snapshots.filter(
      (s: { name: string }) => s.name !== 'escapeProbe'
    )
    const lone = convertTraceJsonl([at(90), missing].map((row) => JSON.stringify(row)).join('\n'))
    expect(lone.observations.map((o) => [o.dialog, o.reason])).toEqual([
      ['Agent launcher', 'missing']
    ])
  })

  test('states.ts writes escape-observations.jsonl beside states.jsonl', () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), 'bombadil-escape-'))
    scratch.push(dir)
    const input = path.join(FIXTURES_DIR, RUNE)
    convertTraceJsonlFile(input, path.join(dir, 'states.jsonl'))
    convertTraceJsonlFile(input, path.join(dir, 'rune.states.jsonl'))
    for (const file of ['escape-observations.jsonl', 'rune.escape-observations.jsonl']) {
      const lines = readFileSync(path.join(dir, file), 'utf8').trim().split('\n')
      expect(lines.map((line) => JSON.parse(line).outcome)).toEqual(['closed', 'open'])
      expect(Object.keys(JSON.parse(lines[0]!))).toEqual([
        'index',
        'seq',
        'client',
        'dialog',
        'outcome',
        'reason',
        'presses',
        'focusTag',
        'focusRole',
        'focusName',
        'elapsedMs',
        'removed'
      ])
    }
  })
})

function dom(html: string, url = 'http://127.0.0.1:8196/#/c/chat-1') {
  const { window } = new JSDOM(html, { url })
  return { document: window.document, window }
}

/** A page whose Escape handler runs `onEscape(document)`. */
function page(html: string, onEscape: (doc: Document) => void, url?: string) {
  const p = dom(html, url)
  p.document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') onEscape(p.document)
  })
  return p
}

const removeDialog = (doc: Document) =>
  setTimeout(() => doc.querySelector('[role="dialog"]')?.remove(), 30)

describe('runEscapeProbe presses again only when a layer was visibly removed', () => {
  test('a field that only loses focus keeps its value: one press, open', async () => {
    const p = page(
      '<div role="dialog" aria-label="Preferences"><input aria-label="Search settings" value="zoom"></div><canvas tabindex="0"></canvas>',
      (doc) => (doc.querySelector('canvas') as HTMLElement).focus()
    )
    ;(p.document.querySelector('input') as HTMLElement).focus()
    const record = await runEscapeProbe(p.document, p.window)
    expect(record.presses.map((press) => [press.removed, press.after.focusTag])).toEqual([
      [[], 'canvas']
    ])
    expect(escapeProbeOutcome(record, 0).outcome).toBe('open')
  }, 10_000)

  test('a field cleared by the first press: the second press closes the dialog', async () => {
    const p = page(
      '<div role="dialog" aria-label="Agent and model selector"><input aria-label="Search agents" value="cla"></div>',
      (doc) => {
        const input = doc.querySelector('input') as HTMLInputElement
        if (input.value) input.value = ''
        else removeDialog(doc)
      }
    )
    const record = await runEscapeProbe(p.document, p.window)
    expect(record.presses.map((press) => press.removed)).toEqual([['query Search agents'], []])
    expect(escapeProbeOutcome(record, 0).outcome).toBe('closed')
  })

  test('Rune: the hidden field blurred to the canvas is not a layer; cleared, it is', async () => {
    const rune = (clear: boolean) => {
      const p = page(
        '<div data-rune-a11y=""><div role="dialog" aria-label="Agent and model selector"><button>Close</button></div></div>' +
          '<textarea aria-label="Search models and agents"></textarea><canvas tabindex="0"></canvas>',
        (doc) => {
          const field = doc.querySelector('textarea') as HTMLTextAreaElement
          if (clear && field.value) field.value = ''
          else if (!field.value) removeDialog(doc)
          else (doc.querySelector('canvas') as HTMLElement).focus()
        },
        'http://127.0.0.1:8197/rune/#/'
      )
      const field = p.document.querySelector('textarea') as HTMLTextAreaElement
      field.value = 'zzq'
      field.focus()
      return runEscapeProbe(p.document, p.window)
    }
    const blurred = await rune(false)
    expect([blurred.presses.length, escapeProbeOutcome(blurred, 0).outcome]).toEqual([1, 'open'])
    const cleared = await rune(true)
    expect(cleared.presses.map((press) => press.removed)).toEqual([
      ['query Search models and agents'],
      []
    ])
    expect(escapeProbeOutcome(cleared, 0).outcome).toBe('closed')
  }, 10_000)

  test('a recorder that stops recording is a layer; a swapped dialog is open after one press', async () => {
    const recorder = page(
      '<div role="dialog" aria-label="Shortcut Menu"><button data-recording="true" aria-label="Record Zoom out shortcut">Press keys…</button></div>',
      (doc) => {
        const button = doc.querySelector('button')!
        if (button.getAttribute('data-recording') === 'true')
          button.removeAttribute('data-recording')
        else removeDialog(doc)
      }
    )
    const stopped = await runEscapeProbe(recorder.document, recorder.window)
    expect(stopped.presses.map((press) => press.removed)).toEqual([
      ['recorder Record Zoom out shortcut'],
      []
    ])
    const swap = page('<div role="dialog" aria-label="Preferences"></div>', (doc) => {
      doc.querySelector('[role="dialog"]')!.setAttribute('aria-label', 'Report a bug')
    })
    const swapped = await runEscapeProbe(swap.document, swap.window)
    expect(swapped.presses.map((press) => press.after.stack)).toEqual([['Report a bug']])
    expect(escapeProbeOutcome(swapped, 0).outcome).toBe('open')
  }, 10_000)

  test('a newer probe supersedes an older one; the counter survives a reload in session storage', async () => {
    const p = dom('<div role="dialog" aria-label="Preferences"></div>')
    const older = runEscapeProbe(p.document, p.window)
    await new Promise((resolve) => setTimeout(resolve, 120))
    const newer = await runEscapeProbe(p.document, p.window, 300)
    const first = await older
    expect([first.seq, first.complete, newer.seq]).toEqual([1, false, 2])
    const published = (p.window as unknown as Record<string, EscapeProbeRecord>)[ESCAPE_PROBE_KEY]!
    expect(published.seq).toBe(2)
    // A reload clears window state but not session storage.
    delete (p.window as unknown as Record<string, unknown>)[ESCAPE_PROBE_KEY]
    expect((await runEscapeProbe(p.document, p.window, 100)).seq).toBe(3)
  }, 10_000)

  test('a press the budget cut is unrecorded', async () => {
    const p = dom('<div role="dialog" aria-label="Preferences"></div>')
    const cut = await runEscapeProbe(p.document, p.window, 300)
    expect([cut.truncated, escapeProbeOutcome(cut, 0)]).toEqual([
      true,
      { outcome: 'unrecorded', reason: 'truncated' }
    ])
  })

  test('Escape on a focused same-origin frame goes into the frame, not to the page', async () => {
    const p = dom('<div role="dialog" aria-label="Agent launcher"></div><iframe></iframe>')
    let pageKeys = 0
    p.document.addEventListener('keydown', () => pageKeys++)
    const frame = p.document.querySelector('iframe') as HTMLIFrameElement
    let frameKeys = 0
    frame.contentDocument!.addEventListener('keydown', () => frameKeys++)
    frame.focus()
    const record = await runEscapeProbe(p.document, p.window, 300)
    expect([record.presses[0]!.keyTarget, pageKeys, frameKeys]).toEqual(['frame', 0, 1])
  })
})

describe('probe records never hold typed text', () => {
  test('the React composer with typed text is recorded without a name', () => {
    const p = dom(fixtureText('react-alpha-chat.dom'))
    const composer = p.document.querySelector('[data-composer-editor="true"]') as HTMLElement
    composer.textContent = 'my secret prompt'
    const dialog = p.document.createElement('div')
    dialog.setAttribute('role', 'dialog')
    dialog.setAttribute('aria-label', 'Preferences')
    p.document.body.append(dialog)
    composer.focus()
    expect(p.document.activeElement).toBe(composer)
    const facts = observeEscapeFacts(p.document, p.window)
    expect(facts).toMatchObject({ stack: ['Preferences'], focusTag: 'div', focusName: null })
    expect(JSON.stringify(facts)).not.toContain('secret')
  })

  test('focus names come from aria-label or aria-labelledby on controls only', () => {
    const p = dom(
      '<span id="l">Record Zoom out shortcut</span>' +
        '<button id="a" aria-labelledby="l">Press keys…</button>' +
        '<button id="b">Typed-looking text</button>' +
        '<input id="c" aria-label="Title" value="secret">' +
        '<div id="d" tabindex="0" aria-label="Region">Connect another device</div>' +
        '<div id="e" role="textbox" aria-label="Message">secret</div>'
    )
    const name = (id: string) => escapeFocusName(p.document, p.document.getElementById(id))
    expect(['a', 'b', 'c', 'd', 'e'].map(name)).toEqual([
      'Record Zoom out shortcut',
      null,
      null,
      null,
      null
    ])
  })
})
