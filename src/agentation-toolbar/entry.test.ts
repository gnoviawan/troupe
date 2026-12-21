import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { GUIDE_POPOVER_REOPEN_DELAY_MS, GUIDE_SYNC_RETRY_MS, mountOverlay } from './entry'
import { computeGuideBadgeLayout } from './ruler-layout'

function dispatchPointer(
  target: EventTarget,
  type: string,
  init: { clientX?: number; clientY?: number; button?: number; shiftKey?: boolean } = {}
): void {
  const ev = new Event(type, { bubbles: true, cancelable: true }) as PointerEvent
  Object.defineProperty(ev, 'clientX', { value: init.clientX ?? 0 })
  Object.defineProperty(ev, 'clientY', { value: init.clientY ?? 0 })
  Object.defineProperty(ev, 'button', { value: init.button ?? 0 })
  Object.defineProperty(ev, 'shiftKey', { value: Boolean(init.shiftKey) })
  target.dispatchEvent(ev)
}

interface OutboxEntry {
  reqId: string
  kind: 'annotation' | 'action'
  payload: { output?: string }
}

interface OutboxOwner {
  drainOutbox: () => Array<Record<string, unknown>>
}

/** The transport's queued envelopes without draining them (test-only peek). */
function peekOutbox(overlay: OutboxOwner): OutboxEntry[] {
  return (overlay as unknown as { transport: { outbox: OutboxEntry[] } }).transport.outbox
}

/** The queue as JSON text, or null when empty, like the old DOM attribute. */
function queuedText(overlay: OutboxOwner): string | null {
  const queue = peekOutbox(overlay)
  return queue.length > 0 ? JSON.stringify(queue) : null
}

function readOutbox(overlay: OutboxOwner): OutboxEntry[] {
  return [...peekOutbox(overlay)]
}

function actionOutput(entry: OutboxEntry): Record<string, unknown> {
  return JSON.parse(entry.payload.output ?? '{}') as Record<string, unknown>
}

/** The first queued action whose output has `kind`. */
function findAction(queue: OutboxEntry[], kind: string): OutboxEntry | undefined {
  return queue.find((e) => e.kind === 'action' && actionOutput(e).kind === kind)
}

/** Acknowledge every queued outbox entry, as the host bridge does on its poll. */
async function ackOutbox(
  overlay: OutboxOwner & { dispatch: (cmd: never) => void },
  sessionId = 'sess-guides'
): Promise<void> {
  await vi.waitFor(() => {
    expect(queuedText(overlay)).toBeTruthy()
  })
  const queue = overlay.drainOutbox() as unknown as OutboxEntry[]
  for (const entry of queue) {
    overlay.dispatch({ type: 'outbox_ack', reqId: entry.reqId, ok: true, sessionId } as never)
  }
}

describe('computeGuideBadgeLayout', () => {
  it('staggers adjacent vertical and horizontal guide badges into non-overlapping lanes', () => {
    const layout = computeGuideBadgeLayout(
      [
        { id: 'v1', axis: 'vertical', pos: 369 },
        { id: 'v2', axis: 'vertical', pos: 390 },
        { id: 'h1', axis: 'horizontal', pos: 100 },
        { id: 'h2', axis: 'horizontal', pos: 112 }
      ],
      1280,
      800
    )

    expect(layout.get('v1')?.bottom).toBe(14)
    expect(layout.get('v2')?.bottom).toBe(38)
    expect(layout.get('h1')?.left).toBe(16)
    expect(layout.get('h2')?.left).toBe(132)
  })

  it('reflows overflowing horizontal guide badges vertically on narrow 320px viewports without overlap', () => {
    const layout = computeGuideBadgeLayout(
      [
        { id: 'h1', axis: 'horizontal', pos: 64 },
        { id: 'h2', axis: 'horizontal', pos: 65 },
        { id: 'h3', axis: 'horizontal', pos: 66 },
        { id: 'h4', axis: 'horizontal', pos: 67 }
      ],
      320,
      640
    )

    const placements = ['h1', 'h2', 'h3', 'h4'].map((id) => layout.get(id)!)
    for (let i = 0; i < placements.length; i += 1) {
      for (let j = i + 1; j < placements.length; j += 1) {
        const a = placements[i]
        const b = placements[j]
        const sameColumn = Math.abs(a.left - b.left) < 68
        const verticalOverlap = Math.abs((a.top ?? 0) - (b.top ?? 0)) < 20
        expect(sameColumn && verticalOverlap).toBe(false)
      }
    }
  })

  it('tracks actual wide horizontal badge widths so adjacent offset badges never overlap', () => {
    const layout = computeGuideBadgeLayout(
      [
        { id: 'h1', axis: 'horizontal', pos: 100, deltaPx: 24 },
        { id: 'h2', axis: 'horizontal', pos: 101, deltaPx: 23 }
      ],
      800,
      600
    )
    const p1 = layout.get('h1')!
    const p2 = layout.get('h2')!
    const estWidth1 = Math.ceil(p1.text.length * 7.2 + 18)
    expect(p2.left).toBeGreaterThanOrEqual(p1.left + estWidth1 + 6)
  })
})

describe('TroupeAnnotationOverlay', () => {
  let targetEl: HTMLHeadingElement

  beforeEach(() => {
    vi.useFakeTimers()
    document.body.innerHTML = ''
    targetEl = document.createElement('h1')
    targetEl.className = 'hero-title'
    targetEl.textContent = 'Bikin Absen Jadi Efisien'
    targetEl.getBoundingClientRect = () =>
      ({
        x: 200,
        y: 120,
        left: 200,
        top: 120,
        right: 800,
        bottom: 240,
        width: 600,
        height: 120,
        toJSON: () => ({})
      }) as DOMRect
    document.body.appendChild(targetEl)

    Object.defineProperty(document, 'elementFromPoint', {
      configurable: true,
      writable: true,
      value: vi.fn(() => targetEl)
    })
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      cb(0)
      return 1
    })
    ;(window as unknown as Record<string, unknown>).__TERMUL_TAB_ID__ = 'tab-1'
  })

  afterEach(() => {
    const win = window as unknown as {
      __TROUPE_ANNOTATE__?: { unmount: () => void }
      __TERMUL_AGENTATION_ENDPOINT__?: string
      __TERMUL_TAB_ID__?: string
    }
    win.__TROUPE_ANNOTATE__?.unmount()
    delete win.__TERMUL_AGENTATION_ENDPOINT__
    delete win.__TERMUL_TAB_ID__
    vi.useRealTimers()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  function setupOverlay(bridgeNonce: string | null = 'test-nonce') {
    const overlay = mountOverlay(bridgeNonce)
    overlay.dispatch({ type: 'set_active', active: true })
    const host = document.getElementById('termul-agentation-host') as HTMLDivElement
    const shadow = host.shadowRoot as ShadowRoot
    const layer = shadow.querySelector('.layer') as HTMLDivElement
    return { overlay, host, shadow, layer }
  }

  it('keeps selected element highlight visible while Comment popover is open until cancelled', () => {
    const { shadow, layer } = setupOverlay()

    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    const selectedBox = shadow.querySelector('.selected-box') as HTMLDivElement
    expect(shadow.querySelector('.popover')).toBeTruthy()
    expect(selectedBox.style.display).toBe('block')
    expect(selectedBox.style.left).toBe('200px')
    expect(selectedBox.style.width).toBe('600px')

    const cancelBtn = shadow.querySelector('.btn-sec') as HTMLButtonElement
    cancelBtn.click()
    expect(shadow.querySelector('.popover')).toBeNull()
    expect(selectedBox.style.display).toBe('none')
  })

  it('leaves the drag box to the host after set_host_drag_box and still makes the annotation', () => {
    const { overlay, shadow, layer } = setupOverlay()
    const dragBox = shadow.querySelector('.drag-box') as HTMLDivElement

    overlay.dispatch({ type: 'set_tool', tool: 'rectangle' })
    dispatchPointer(layer, 'pointerdown', { clientX: 100, clientY: 80, button: 0 })
    dispatchPointer(layer, 'pointermove', { clientX: 420, clientY: 280 })
    expect(dragBox.style.display).toBe('block')
    dispatchPointer(layer, 'pointerup', { clientX: 420, clientY: 280, button: 0 })
    ;(shadow.querySelector('.btn-sec') as HTMLButtonElement).click()

    overlay.dispatch({ type: 'set_host_drag_box', on: true } as never)
    for (const tool of ['rectangle', 'screenshot-area'] as const) {
      overlay.dispatch({ type: 'set_tool', tool })
      dispatchPointer(layer, 'pointerdown', { clientX: 100, clientY: 80, button: 0 })
      dispatchPointer(layer, 'pointermove', { clientX: 420, clientY: 280 })
      expect(dragBox.style.display, tool).toBe('none')
    }
    overlay.dispatch({ type: 'set_tool', tool: 'rectangle' })
    dispatchPointer(layer, 'pointerdown', { clientX: 100, clientY: 80, button: 0 })
    dispatchPointer(layer, 'pointermove', { clientX: 420, clientY: 280 })
    dispatchPointer(layer, 'pointerup', { clientX: 420, clientY: 280, button: 0 })

    const selectedBox = shadow.querySelector('.selected-box') as HTMLDivElement
    expect(shadow.querySelector('.popover')).toBeTruthy()
    expect(selectedBox.style.display).toBe('block')
    expect(selectedBox.style.left).toBe('100px')
    expect(selectedBox.style.top).toBe('80px')
    expect(selectedBox.style.width).toBe('320px')
    expect(selectedBox.style.height).toBe('200px')
  })

  it('keeps drawn rectangle outline visible while Rectangle popover is open until cancelled', () => {
    const { overlay, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'rectangle' })

    dispatchPointer(layer, 'pointerdown', { clientX: 100, clientY: 80, button: 0 })
    dispatchPointer(layer, 'pointermove', { clientX: 420, clientY: 280 })
    dispatchPointer(layer, 'pointerup', { clientX: 420, clientY: 280, button: 0 })

    const selectedBox = shadow.querySelector('.selected-box') as HTMLDivElement
    expect(shadow.querySelector('.popover')).toBeTruthy()
    expect(selectedBox.classList.contains('rect')).toBe(true)
    expect(selectedBox.style.display).toBe('block')
    expect(selectedBox.style.left).toBe('100px')
    expect(selectedBox.style.top).toBe('80px')
    expect(selectedBox.style.width).toBe('320px')
    expect(selectedBox.style.height).toBe('200px')
  })

  it('shows live ruler guide preview on hover without blue element highlight in Ruler mode', () => {
    const { overlay, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })

    dispatchPointer(layer, 'pointermove', { clientX: 424, clientY: 180, shiftKey: false })

    const hoverBox = shadow.querySelector('.hover-box') as HTMLDivElement
    const previewLine = shadow.querySelector('.guide-preview') as HTMLDivElement
    const previewBadge = shadow.querySelector('.guide-preview-badge') as HTMLDivElement

    expect(hoverBox.style.display).toBe('none')
    expect(previewLine.style.display).toBe('block')
    expect(previewLine.classList.contains('vertical')).toBe(true)
    expect(previewLine.style.left).toBe('424px')
    expect(previewBadge.style.display).toBe('block')
    expect(previewBadge.textContent).toContain('x 424px')

    // Holding Shift switches preview to horizontal immediately
    dispatchPointer(layer, 'pointermove', { clientX: 424, clientY: 180, shiftKey: true })
    expect(previewLine.classList.contains('horizontal')).toBe(true)
    expect(previewLine.style.top).toBe('180px')
    expect(previewBadge.textContent).toContain('y 180px')
  })

  it('defaults to horizontal guide preview and placement when set_tool specifies axis horizontal', () => {
    const { overlay, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler', axis: 'horizontal' })

    dispatchPointer(layer, 'pointermove', { clientX: 424, clientY: 220, shiftKey: false })

    const previewLine = shadow.querySelector('.guide-preview') as HTMLDivElement
    const previewBadge = shadow.querySelector('.guide-preview-badge') as HTMLDivElement
    expect(previewLine.classList.contains('horizontal')).toBe(true)
    expect(previewLine.style.top).toBe('220px')
    expect(previewBadge.textContent).toContain('H · y 220px')
    expect(previewBadge.textContent).toContain('Shift: V')

    // Clicking places a horizontal guide directly without needing Shift
    dispatchPointer(layer, 'pointerdown', { clientX: 424, clientY: 220, button: 0 })
    const guideHit = shadow.querySelector('.guide-hit.horizontal') as HTMLDivElement
    expect(guideHit).toBeTruthy()
    expect(guideHit.style.top).toBe('220px')

    // Dragging the horizontal guide moves vertically along Y
    dispatchPointer(guideHit, 'pointerdown', { clientX: 424, clientY: 220, button: 0 })
    dispatchPointer(window, 'pointermove', { clientX: 424, clientY: 290 })
    dispatchPointer(window, 'pointerup', { clientX: 424, clientY: 290, button: 0 })
    const movedHit = shadow.querySelector('.guide-hit.horizontal') as HTMLDivElement
    expect(movedHit.style.top).toBe('290px')

    // Holding Shift while in horizontal mode temporarily toggles preview to vertical
    dispatchPointer(layer, 'pointermove', { clientX: 424, clientY: 290, shiftKey: true })
    expect(previewLine.classList.contains('vertical')).toBe(true)
    expect(previewBadge.textContent).toContain('V · x 424px')
  })

  it('auto-hides guide popover on drag, waits 2000ms after drag end, and resets timer on re-drag', () => {
    const { overlay, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })

    // Place vertical guide at x=400 -> popover opens
    dispatchPointer(layer, 'pointerdown', { clientX: 400, clientY: 200, button: 0 })
    expect(shadow.querySelector('.popover')).toBeTruthy()

    const guideHit = shadow.querySelector('.guide-hit.vertical') as HTMLDivElement
    expect(guideHit).toBeTruthy()
    expect(guideHit.querySelector('.guide-handle')).toBeTruthy()

    // Start dragging guide from 400 -> 460
    dispatchPointer(guideHit, 'pointerdown', { clientX: 400, clientY: 200, button: 0 })
    dispatchPointer(window, 'pointermove', { clientX: 460, clientY: 200 })

    // Comment popover immediately auto-hides while dragging
    expect(shadow.querySelector('.popover')).toBeNull()

    // Release drag
    dispatchPointer(window, 'pointerup', { clientX: 460, clientY: 200, button: 0 })
    expect(shadow.querySelector('.popover')).toBeNull()

    // After 1500ms, still hidden — start dragging again to verify timer reset
    vi.advanceTimersByTime(1500)
    expect(shadow.querySelector('.popover')).toBeNull()

    const refreshedHit = shadow.querySelector('.guide-hit.vertical') as HTMLDivElement
    dispatchPointer(refreshedHit, 'pointerdown', { clientX: 460, clientY: 200, button: 0 })
    dispatchPointer(window, 'pointermove', { clientX: 500, clientY: 200 })
    dispatchPointer(window, 'pointerup', { clientX: 500, clientY: 200, button: 0 })

    // 1999ms after second drag: still hidden
    vi.advanceTimersByTime(GUIDE_POPOVER_REOPEN_DELAY_MS - 1)
    expect(shadow.querySelector('.popover')).toBeNull()

    // At 2000ms: popover reopens with updated position x = 500px
    vi.advanceTimersByTime(1)
    const reopened = shadow.querySelector('.popover') as HTMLDivElement
    expect(reopened).toBeTruthy()
    expect(reopened.textContent).toContain('x = 500px')
  })

  it('hides BOTH annotations and ruler guides when set_pins_hidden is true', () => {
    const { overlay, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })
    dispatchPointer(layer, 'pointerdown', { clientX: 320, clientY: 180, button: 0 })
    expect(shadow.querySelectorAll('.guide-hit').length).toBe(1)
    expect(shadow.querySelectorAll('.guide-badge').length).toBe(1)

    overlay.dispatch({ type: 'set_pins_hidden', hidden: true })
    expect(shadow.querySelectorAll('.guide-hit').length).toBe(0)
    expect(shadow.querySelectorAll('.guide-badge').length).toBe(0)

    overlay.dispatch({ type: 'set_pins_hidden', hidden: false })
    expect(shadow.querySelectorAll('.guide-hit').length).toBe(1)
    expect(shadow.querySelectorAll('.guide-badge').length).toBe(1)
  })

  it('falls back to the host DOM outbox bridge when fetch fails and completes on outbox_ack', async () => {
    ;(window as unknown as Record<string, unknown>).__TERMUL_AGENTATION_ENDPOINT__ =
      'http://127.0.0.1:9999/secret'
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('CSP blocked')))

    const { overlay, host, shadow, layer } = setupOverlay()
    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })

    const textarea = shadow.querySelector('.pop-input') as HTMLTextAreaElement
    textarea.value = 'Fix hero spacing'
    const addBtn = shadow.querySelector('.btn-pri') as HTMLButtonElement
    addBtn.click()

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })

    const queued = JSON.parse(queuedText(overlay) as string) as Array<{
      reqId: string
      nonce: string
      kind: string
      payload: { comment: string }
    }>
    expect(queued).toHaveLength(1)
    expect(queued[0].nonce).toBe('test-nonce')
    expect(queued[0].kind).toBe('annotation')
    expect(queued[0].payload.comment).toBe('Fix hero spacing')

    overlay.dispatch({
      type: 'outbox_ack',
      reqId: queued[0].reqId,
      ok: true,
      id: 'ann-bridge-1',
      sessionId: 'sess-1'
    })

    await vi.waitFor(() => {
      expect(shadow.querySelector('.popover')).toBeNull()
      expect(shadow.querySelectorAll('.pin').length).toBe(1)
    })
  })

  it('hides selectedBox, dragBox, and suppresses comment hoverBox when pinsHidden is true and restores selectedBox on show', () => {
    const { overlay, shadow, layer } = setupOverlay()
    const hoverBox = shadow.querySelector('.hover-box') as HTMLDivElement
    const selectedBox = shadow.querySelector('.selected-box') as HTMLDivElement

    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    expect(selectedBox.style.display).toBe('block')

    overlay.dispatch({ type: 'set_pins_hidden', hidden: true })
    expect(selectedBox.style.display).toBe('none')

    // Re-enabling visibility while popover is still open restores selectedBox
    overlay.dispatch({ type: 'set_pins_hidden', hidden: false })
    expect(selectedBox.style.display).toBe('block')

    // Close popover, hide visuals, then verify comment hover/click, rectangle, and ruler are gated while screenshot-area still works
    ;(shadow.querySelector('.btn-sec') as HTMLButtonElement).click()
    overlay.dispatch({ type: 'set_pins_hidden', hidden: true })
    dispatchPointer(layer, 'pointermove', { clientX: 300, clientY: 160 })
    expect(hoverBox.style.display).toBe('none')
    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    expect(shadow.querySelector('.popover')).toBeNull()

    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })
    dispatchPointer(layer, 'pointerdown', { clientX: 320, clientY: 160, button: 0 })
    expect(shadow.querySelector('.popover')).toBeNull()

    overlay.dispatch({ type: 'set_tool', tool: 'screenshot-area' })
    dispatchPointer(layer, 'pointerdown', { clientX: 100, clientY: 100, button: 0 })
    dispatchPointer(layer, 'pointermove', { clientX: 250, clientY: 220 })
    expect((shadow.querySelector('.drag-box') as HTMLDivElement).style.display).toBe('block')
  })

  it('enables passthrough on guides and pins during screenshot-area and rectangle tools', () => {
    const { overlay, shadow } = setupOverlay()
    const guidesLayer = shadow.querySelector('.guides-layer') as HTMLDivElement
    const pinsLayer = shadow.querySelector('.pins-layer') as HTMLDivElement

    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })
    expect(guidesLayer.classList.contains('passthrough')).toBe(false)

    overlay.dispatch({ type: 'set_tool', tool: 'screenshot-area' })
    expect(guidesLayer.classList.contains('passthrough')).toBe(true)
    expect(pinsLayer.classList.contains('passthrough')).toBe(true)

    overlay.dispatch({ type: 'set_tool', tool: 'rectangle' })
    expect(guidesLayer.classList.contains('passthrough')).toBe(true)

    overlay.dispatch({ type: 'set_tool', tool: 'comment' })
    expect(guidesLayer.classList.contains('passthrough')).toBe(false)
  })

  it('temporarily hides and restores overlay host on set_capture_hidden', () => {
    const { overlay, host } = setupOverlay()
    expect(host.style.display).toBe('')

    overlay.dispatch({ type: 'set_capture_hidden', hidden: true })
    expect(host.style.display).toBe('none')

    overlay.dispatch({ type: 'set_capture_hidden', hidden: false })
    expect(host.style.display).toBe('')
  })

  it('reports placed ruler guides to the host so they can be copied without a comment', async () => {
    const { overlay, host, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })

    dispatchPointer(layer, 'pointerdown', { clientX: 240, clientY: 120, button: 0 })

    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'guides_changed')).toBeTruthy()
    })
    const synced = actionOutput(findAction(readOutbox(overlay), 'guides_changed') as OutboxEntry)
    expect(synced.guides).toEqual([
      expect.objectContaining({ axis: 'vertical', positionPx: 240, commented: false })
    ])
  })

  it('re-sends the latest guide snapshot with a newer revision when delivery fails', async () => {
    const { overlay, host, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })
    dispatchPointer(layer, 'pointerdown', { clientX: 180, clientY: 120, button: 0 })

    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'guides_changed')).toBeTruthy()
    })
    const first = actionOutput(findAction(readOutbox(overlay), 'guides_changed') as OutboxEntry)
    expect(first.revision).toBe(1)
    expect(typeof first.stream).toBe('string')

    // The host never acknowledges: the bridge times out, then the overlay retries.
    await vi.advanceTimersByTimeAsync(6000 + GUIDE_SYNC_RETRY_MS + 50)
    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'guides_changed')).toBeTruthy()
    })
    const retried = actionOutput(findAction(readOutbox(overlay), 'guides_changed') as OutboxEntry)
    expect(retried.revision).toBe(2)
    expect(retried.stream).toBe(first.stream)
    expect(retried.guides).toEqual(first.guides)
  })

  it('removes a guide named by a host clear command and reports the change', async () => {
    const { overlay, host, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })
    dispatchPointer(layer, 'pointerdown', { clientX: 200, clientY: 120, button: 0 })
    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'guides_changed')).toBeTruthy()
    })
    const first = actionOutput(findAction(readOutbox(overlay), 'guides_changed') as OutboxEntry)
    const guideId = (first.guides as Array<{ id: string }>)[0].id
    await ackOutbox(overlay)

    overlay.dispatch({ type: 'clear', ids: [guideId] })

    expect(shadow.querySelectorAll('.guide-hit').length).toBe(0)
    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })
    const latest = readOutbox(overlay).filter(
      (e) => e.kind === 'action' && actionOutput(e).kind === 'guides_changed'
    )
    expect(actionOutput(latest[latest.length - 1]).guides).toEqual([])
  })

  it('notifies host to remove saved annotations when removing a guide', async () => {
    const { overlay, host, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })

    // Place vertical guide and save a comment on it
    dispatchPointer(layer, 'pointerdown', { clientX: 350, clientY: 180, button: 0 })
    await ackOutbox(overlay)
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Align edge'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(readOutbox(overlay).some((e) => e.kind === 'annotation')).toBe(true)
    })
    const save = readOutbox(overlay).find((e) => e.kind === 'annotation') as OutboxEntry
    overlay.drainOutbox()
    overlay.dispatch({
      type: 'outbox_ack',
      reqId: save.reqId,
      ok: true,
      id: 'ann-guide-1',
      sessionId: 'sess-g1'
    })

    await vi.waitFor(() => {
      expect(shadow.querySelectorAll('.pin').length).toBe(1)
    })

    // Click guide to reopen popover and click "Remove guide"
    const guideHit = shadow.querySelector('.guide-hit') as HTMLDivElement
    dispatchPointer(guideHit, 'pointerdown', { clientX: 350, clientY: 180, button: 0 })
    dispatchPointer(window, 'pointerup', { clientX: 350, clientY: 180, button: 0 })
    const removeBtn = shadow.querySelector('.pop-link') as HTMLButtonElement
    expect(removeBtn.textContent).toBe('Remove guide')
    removeBtn.click()

    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'annotations_removed')).toBeTruthy()
    })
    const removed = findAction(readOutbox(overlay), 'annotations_removed') as OutboxEntry
    expect(actionOutput(removed)).toMatchObject({
      kind: 'annotations_removed',
      ids: ['ann-guide-1']
    })
    expect(shadow.querySelectorAll('.pin').length).toBe(0)
  })

  it('does not restore selectedBox after failed save when popover was closed with Escape', async () => {
    const { overlay, shadow, layer } = setupOverlay()
    const selectedBox = shadow.querySelector('.selected-box') as HTMLDivElement

    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Will time out'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })

    // Close popover with Escape while save is in flight
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(shadow.querySelector('.popover')).toBeNull()
    expect(selectedBox.style.display).toBe('none')

    // Advance past OUTBOX_TIMEOUT_MS so save fails
    await vi.advanceTimersByTimeAsync(6500)
    expect(selectedBox.style.display).toBe('none')
    expect(queuedText(overlay)).toBeNull()
  })

  it('coalesces initial host-bridge submissions so both reuse the first acknowledged sessionId', async () => {
    const { overlay, host, shadow, layer } = setupOverlay()

    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'First comment'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })
    const firstQueue = JSON.parse(queuedText(overlay) as string) as Array<{
      reqId: string
      sessionId?: string
    }>
    expect(firstQueue).toHaveLength(1)
    expect(firstQueue[0].sessionId).toBeUndefined()
    overlay.drainOutbox()

    // Press Escape and immediately submit a second comment before first ack arrives
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Second comment'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    // Second submission waits until first ack provides sessionId
    await Promise.resolve()
    expect(queuedText(overlay)).toBeNull()

    overlay.dispatch({
      type: 'outbox_ack',
      reqId: firstQueue[0].reqId,
      ok: true,
      id: 'ann-1',
      sessionId: 'sess-shared'
    })

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })
    const secondQueue = JSON.parse(queuedText(overlay) as string) as Array<{
      reqId: string
      sessionId?: string
    }>
    expect(secondQueue).toHaveLength(1)
    expect(secondQueue[0].sessionId).toBe('sess-shared')
  })

  it('skips HTTP fallback when a timed-out outbox envelope was already drained by the host', async () => {
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ id: 'dup' }) })
    vi.stubGlobal('fetch', fetchMock)
    ;(window as unknown as Record<string, unknown>).__TERMUL_AGENTATION_ENDPOINT__ =
      'http://127.0.0.1:9999/secret'

    const origLocation = window.location
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...origLocation, protocol: 'https:', href: 'https://absenin.id/' }
    })

    try {
      const { overlay, shadow, layer } = setupOverlay()
      dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
      ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Drained comment'
      ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

      await vi.waitFor(() => {
        expect(queuedText(overlay)).toBeTruthy()
      })
      // Host drains the attribute, then ack is lost/slow until timeout
      overlay.drainOutbox()

      await vi.advanceTimersByTimeAsync(6500)
      expect(fetchMock).not.toHaveBeenCalled()
    } finally {
      Object.defineProperty(window, 'location', { configurable: true, value: origLocation })
    }
  })

  it('skips HTTP fallback when overlay is destroyed after host already drained the outbox', async () => {
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => ({ id: 'dup' }) })
    vi.stubGlobal('fetch', fetchMock)
    ;(window as unknown as Record<string, unknown>).__TERMUL_AGENTATION_ENDPOINT__ =
      'http://127.0.0.1:9999/secret'

    const origLocation = window.location
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: { ...origLocation, protocol: 'https:', href: 'https://absenin.id/' }
    })

    try {
      const { overlay, host, shadow, layer } = setupOverlay()
      dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
      ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Drained before unmount'
      ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

      await vi.waitFor(() => {
        expect(queuedText(overlay)).toBeTruthy()
      })
      // Host drains the attribute before overlay unmounts
      overlay.drainOutbox()
      overlay.destroy()

      await Promise.resolve()
      await Promise.resolve()
      expect(fetchMock).not.toHaveBeenCalled()
    } finally {
      Object.defineProperty(window, 'location', { configurable: true, value: origLocation })
    }
  })

  it('suppresses pin and requests backend deletion if a guide was removed while its save was in flight', async () => {
    const { overlay, host, shadow, layer } = setupOverlay()
    overlay.dispatch({ type: 'set_tool', tool: 'ruler' })

    dispatchPointer(layer, 'pointerdown', { clientX: 360, clientY: 180, button: 0 })
    await ackOutbox(overlay)
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Late guide comment'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(readOutbox(overlay).some((e) => e.kind === 'annotation')).toBe(true)
    })
    const save = readOutbox(overlay).find((e) => e.kind === 'annotation') as OutboxEntry
    overlay.drainOutbox()

    // Reopen guide popover and delete guide BEFORE the in-flight save ack arrives
    const guideHit = shadow.querySelector('.guide-hit') as HTMLDivElement
    dispatchPointer(guideHit, 'pointerdown', { clientX: 360, clientY: 180, button: 0 })
    dispatchPointer(window, 'pointerup', { clientX: 360, clientY: 180, button: 0 })
    ;(shadow.querySelector('.pop-link') as HTMLButtonElement).click()

    // Late save ack arrives for the already-deleted guide
    overlay.dispatch({
      type: 'outbox_ack',
      reqId: save.reqId,
      ok: true,
      id: 'ann-late-guide',
      sessionId: 'sess-g-late'
    })

    await vi.waitFor(() => {
      expect(findAction(readOutbox(overlay), 'annotations_removed')).toBeTruthy()
    })
    expect(shadow.querySelectorAll('.pin').length).toBe(0)
    const cleanup = findAction(readOutbox(overlay), 'annotations_removed') as OutboxEntry
    expect(actionOutput(cleanup)).toMatchObject({
      kind: 'annotations_removed',
      ids: ['ann-late-guide']
    })
  })

  it('records sessionId from a late outbox_ack so later submissions join the same session', async () => {
    const { overlay, host, shadow, layer } = setupOverlay()

    dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'First timed-out comment'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })
    const firstQueue = JSON.parse(queuedText(overlay) as string) as Array<{
      reqId: string
    }>
    overlay.drainOutbox()

    // First request times out after host drained it
    await vi.advanceTimersByTimeAsync(6500)

    // Late ACK arrives after timeout removed pending entry
    overlay.dispatch({
      type: 'outbox_ack',
      reqId: firstQueue[0].reqId,
      ok: true,
      id: 'ann-late-1',
      sessionId: 'sess-from-late-ack'
    })

    // Next submission must reuse the sessionId captured from the late ACK
    ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Follow-up comment'
    ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

    await vi.waitFor(() => {
      expect(queuedText(overlay)).toBeTruthy()
    })
    const nextQueue = JSON.parse(queuedText(overlay) as string) as Array<{
      sessionId?: string
    }>
    expect(nextQueue[0].sessionId).toBe('sess-from-late-ack')
  })

  it('reports a detached overlay as not mounted and rebuilds it on the next mount', () => {
    const { overlay } = setupOverlay()
    const api = () =>
      (window as unknown as { __TROUPE_ANNOTATE__: { mounted: () => boolean } }).__TROUPE_ANNOTATE__
    expect(api().mounted()).toBe(true)

    document.documentElement.replaceChild(document.createElement('body'), document.body)
    expect(api().mounted()).toBe(false)

    const fresh = mountOverlay('test-nonce')
    expect(fresh).not.toBe(overlay)
    expect(api().mounted()).toBe(true)
    expect(document.getElementById('termul-agentation-host')).not.toBeNull()
  })

  describe('host bridge isolation (#2401)', () => {
    function pageWorldApi() {
      return (
        window as unknown as {
          __TROUPE_ANNOTATE__: { drain: () => unknown[] }
        }
      ).__TROUPE_ANNOTATE__
    }

    it('ignores a page script that sets the old command attribute and fires the old event', () => {
      const { host } = setupOverlay()
      expect(host.style.display).toBe('')

      host.setAttribute(
        'data-troupe-command',
        JSON.stringify({ type: 'set_active', active: false })
      )
      host.dispatchEvent(new Event('troupe-annotate-command'))
      host.setAttribute(
        'data-troupe-command',
        JSON.stringify({ type: 'outbox_ack', reqId: 'ov-1-1', ok: true, id: 'forged' })
      )
      host.dispatchEvent(new Event('troupe-annotate-command'))

      expect(host.style.display).toBe('')
      expect(host.getAttribute('data-troupe-command')).not.toBeNull()
    })

    it('never drains an envelope a page script appends to a DOM attribute', () => {
      const { overlay, host } = setupOverlay()
      const forged = JSON.stringify([
        {
          reqId: 'forged-1',
          nonce: 'test-nonce',
          kind: 'annotation',
          payload: { comment: 'forged', x: 1, y: 1, element: 'a', elementPath: 'a' }
        }
      ])
      host.setAttribute('data-troupe-outbox', forged)
      document.body.setAttribute('data-troupe-outbox', forged)

      expect(overlay.drainOutbox()).toEqual([])
      expect(pageWorldApi().drain()).toEqual([])
      document.body.removeAttribute('data-troupe-outbox')
    })

    it('keeps a real annotation and its nonce out of the DOM and saves it on an ok ack', async () => {
      const { overlay, host, shadow, layer } = setupOverlay()
      dispatchPointer(layer, 'pointerdown', { clientX: 300, clientY: 160, button: 0 })
      ;(shadow.querySelector('.pop-input') as HTMLTextAreaElement).value = 'Real comment'
      ;(shadow.querySelector('.btn-pri') as HTMLButtonElement).click()

      await vi.waitFor(() => {
        expect(queuedText(overlay)).toBeTruthy()
      })
      expect(document.documentElement.outerHTML).not.toContain('test-nonce')
      expect(host.hasAttribute('data-troupe-outbox')).toBe(false)

      const drained = pageWorldApi().drain() as OutboxEntry[] & Array<{ nonce: string }>
      expect(drained).toHaveLength(1)
      expect(drained[0].nonce).toBe('test-nonce')
      expect(drained[0].kind).toBe('annotation')
      expect(pageWorldApi().drain()).toEqual([])

      overlay.dispatch({ type: 'outbox_ack', reqId: drained[0].reqId, ok: true, id: 'ann-real-1' })
      await vi.waitFor(() => {
        expect(shadow.querySelector('.popover')).toBeNull()
        expect(shadow.querySelectorAll('.pin').length).toBe(1)
      })
    })
  })
})
