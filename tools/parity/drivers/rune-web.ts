/**
 * The `rune-web` client: a Rune wasm build in Playwright Chromium.
 *
 * Rune draws into a canvas, so the DOM holds no controls. It does hold Rune's
 * accessibility mirror (`[data-rune-a11y]`): transparent buttons, links,
 * headings, images and text placed over what Rune drew, at the rects Rune
 * laid out. The driver finds a target there by its text or name, acts at that
 * point through Playwright's mouse and keyboard, reads checks from the
 * mirror's text (leaf text, accessible names, and empty-field placeholders),
 * and grabs frames with `page.screenshot`. A target the mirror
 * cannot name (a test id, a CSS selector) is acted on at the point the
 * reference recorded.
 *
 * Rune paints first on a CPU canvas and hands over to WebGPU when the page
 * has an adapter. Headless Chromium here has none unless
 * `TROUPE_RUNE_WEB_GPU=1` adds `--enable-unsafe-webgpu` (SwiftShader), and
 * a headless screenshot of that WebGPU canvas came out blank, so the CPU
 * canvas is the default. Every session records which renderer drew.
 */

import path from 'node:path'
import type { Browser, BrowserContext, Page } from 'playwright'
import { connectSessionStorage, routeConnect } from '../connect-fixture'
import type { PartRects, Rect } from '../diff'
import type { ActionLog, Target } from '../types'
import { TOKEN } from '../world'
import { cssMirrorName } from './css-name'
import {
  type ClientLauncher,
  type Driver,
  describe,
  errorLine,
  type GallerySession,
  GONE_TIMEOUT_MS,
  normalize,
  ordered,
  PARK_POINT,
  PARKS_POINTER,
  type Point,
  type Points,
  PRESENT_TIMEOUT_MS,
  poll,
  SETTLE_AFTER_ACTION_MS
} from './driver'
import { readMirrorText } from './mirror-text'
import { BOOT_TEXT, PHONE_VIEWPORT, playwrightKeys, VIEWPORT } from './react'
import {
  detectRenderer,
  type RuneRenderer,
  runeWebDist,
  type StaticServer,
  serveRuneClient,
  serveStatic,
  WEBGPU_ARGS
} from './rune-apps'
import { checkSwitchOn } from './switch-check'

const READY_TIMEOUT_MS = 60_000
/** Rune asks for the GPU 250 ms after its first CPU frame and gives up after 3 s. */
const HANDOVER_TIMEOUT_MS = 4_000
const SETTLE_BEFORE_GRAB_MS = 300
/** How long a hover takes to repaint before a named click target is found again. */
const HOVER_SETTLE_MS = 120
/** The add menu scales in over this long; a click on its row before it rests can miss. */
const CHOOSE_SETTLE_MS = 400
/** How long a CSS target's name is looked for before the hover retry and the recorded point. */
const CSS_NAME_TIMEOUT_MS = 5_000
const HOVER_FIND_TIMEOUT_MS = 2_000

/** `TROUPE_RUNE_WEB_GPU=1`: offer WebGPU, so Rune hands over from the CPU canvas. */
export const runeWebGpu = () => process.env.TROUPE_RUNE_WEB_GPU === '1'

/** Launch flags for a Chromium that runs a Rune wasm build. */
export const runeWebArgs = (args: string[]) => (runeWebGpu() ? [...args, ...WEBGPU_ARGS] : args)

/**
 * Where the mirror shows `want`: the centre of the smallest visible mirror
 * element whose text (or accessible name) is `want`, or contains it when
 * `exact` is false, with its centre inside `within` when given. Null while
 * no element matches.
 *
 * An exact name also matches a mirror name that adds a state after a comma,
 * as Rune names an explorer row "src, Modified": the row is still "src".
 * With `nth`, the Nth matching element in reading order (top to bottom, then
 * left to right) that holds no other match, instead of the smallest. With
 * `near`, the innermost match nearest that point.
 * `prefer` breaks a tie between kinds of element. `selector` (a name read
 * from a CSS selector) takes only a control whose name is, or starts with,
 * the words. `control`: a control (a
 * button, link, field or an element with a widget role) wins over plain text
 * of the same name, as a React `label` target finds only a control:
 * Settings' "Agents" is a nav button and the heading of its group. `text`:
 * painted text wins over a control whose name holds the words, as React's
 * `getByText` reads text only: the phone's chat title, not the 20 px "More
 * actions for <title>" button beside it.
 */
export function mirrorPoint(
  page: Page,
  want: string,
  exact: boolean,
  within?: Rect,
  nth?: number,
  prefer?: 'control' | 'text' | 'selector',
  part?: string,
  near?: Point,
  role?: string
): Promise<Point | null> {
  return page.evaluate(
    ({ want, exact, within, nth, prefer, part, near, role }) => {
      const flat = (s: string | null) => (s ?? '').replace(/\s+/g, ' ').trim()
      const root = document.querySelector('[data-rune-a11y]')
      if (!root) return null
      const named = (n: string) =>
        exact ? n === want || n.startsWith(`${want}, `) : n.includes(want)
      const CONTROL_ROLES =
        /^(button|link|tab|menuitem|menuitemcheckbox|menuitemradio|option|switch|checkbox|radio|combobox|textbox|slider|treeitem)$/
      const isControl = (el: Element) =>
        /^(BUTTON|A|INPUT|TEXTAREA|SELECT)$/.test(el.tagName) ||
        CONTROL_ROLES.test(el.getAttribute('role') ?? '')
      let hits: { el: Element; area: number; x: number; y: number }[] = []
      for (const el of root.querySelectorAll('*')) {
        const names = [flat(el.textContent), flat(el.getAttribute('aria-label'))]
        if (!names.some(named)) continue
        const r = el.getBoundingClientRect()
        if (r.width <= 0 || r.height <= 0) continue
        const [cx, cy] = [r.x + r.width / 2, r.y + r.height / 2]
        if (
          within &&
          (cx < within.x ||
            cy < within.y ||
            cx > within.x + within.width ||
            cy > within.y + within.height)
        )
          continue
        hits.push({ el, area: r.width * r.height, x: cx, y: cy })
      }
      const isText = (el: Element) => /^(P|SPAN|H[1-6]|LI|LABEL)$/.test(el.tagName)
      // A part of a text: one that starts with it wins over one that holds it later, as a
      // row's title does over its "More actions for <title>" button.
      const leads = (h: (typeof hits)[number]) =>
        [flat(h.el.textContent), flat(h.el.getAttribute('aria-label'))].some((n) =>
          n.startsWith(want)
        )
      if (prefer === 'selector') {
        // A selector's name must name a control and lead its name: "main" in "Commit to main"
        // is not the branch button Rune names "Switch branch".
        hits = hits.filter((h) => isControl(h.el) && (exact || leads(h)))
      } else {
        const kind = prefer === 'control' ? isControl : prefer === 'text' ? isText : null
        if (kind && hits.some((h) => kind(h.el))) hits = hits.filter((h) => kind(h.el))
        // A label's role (a menu item named like the button that opened its menu).
        const roled = (h: (typeof hits)[number]) => h.el.getAttribute('role') === role
        if (role && role !== 'button' && hits.some(roled)) hits = hits.filter(roled)
        if (prefer === 'text' && !exact && hits.some(leads)) hits = hits.filter(leads)
      }
      const leaves = () => hits.filter((h) => !hits.some((o) => o !== h && h.el.contains(o.el)))
      if (nth !== undefined) {
        const hit = leaves().sort((a, b) => a.y - b.y || a.x - b.x)[nth]
        return hit ? { x: hit.x, y: hit.y } : null
      }
      let best: (typeof hits)[number] | null = null
      if (near) {
        const far = (h: (typeof hits)[number]) => Math.hypot(h.x - near.x, h.y - near.y)
        for (const h of leaves()) if (!best || far(h) < far(best)) best = h
      } else {
        for (const h of hits) if (!best || h.area < best.area) best = h
      }
      if (best && part) {
        // The spot of `part` inside the element's text: a link in a mirrored paragraph.
        const walker = document.createTreeWalker(best.el, NodeFilter.SHOW_TEXT)
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          const at = (node.textContent ?? '').indexOf(part)
          if (at < 0) continue
          const range = document.createRange()
          range.setStart(node, at)
          range.setEnd(node, at + part.length)
          const r = range.getClientRects()[0]
          if (r && r.width > 0) return { x: r.x + r.width / 2, y: r.y + r.height / 2 }
        }
        return null
      }
      return best && { x: best.x, y: best.y }
    },
    { want: normalize(want), exact, within, nth, prefer, part, near, role }
  )
}

/**
 * Every string a check can see: leaf text, an accessible name the text does
 * not already contain, and the placeholder of an empty field.
 */
const mirrorText = (page: Page) => page.evaluate(readMirrorText)

/** The old leaf-only read. `PARITY_MIRROR_TRACE=1` compares a check against it. */
const leafText = (page: Page) =>
  page.evaluate(() => {
    const root = document.querySelector('[data-rune-a11y]')
    if (!root) return ''
    return [...root.querySelectorAll('*')]
      .filter((el) => el.children.length === 0)
      .map((el) => el.textContent ?? '')
      .join('\n')
  })

const traceMirror = process.env.PARITY_MIRROR_TRACE === '1'

/**
 * Text and icon boxes from the mirror: its text items and its images. A
 * button's item is the whole control, so it counts as neither.
 */
function mirrorParts(page: Page): Promise<PartRects> {
  return page.evaluate(() => {
    const box = (r: DOMRect) => ({ x: r.x, y: r.y, width: r.width, height: r.height })
    const text: PartRects['text'] = []
    const icons: PartRects['icons'] = []
    const root = document.querySelector('[data-rune-a11y]')
    for (const el of root?.querySelectorAll('*') ?? []) {
      const r = el.getBoundingClientRect()
      if (r.width <= 0 || r.height <= 0) continue
      if (el.getAttribute('role') === 'img') icons.push(box(r))
      else if (/^(P|H[1-6]|A|SPAN)$/.test(el.tagName) && el.textContent?.trim()) text.push(box(r))
    }
    return { text, icons }
  })
}

/**
 * Brings a mirror point that lies past the window's edge into view: Rune
 * mirrors a whole scrolled page, so a control below the fold (About's Reset
 * settings) is found but a click there hits nothing. Wheels the scroller
 * under the point's column toward it and finds the control again.
 */
async function scrollIntoView(
  page: Page,
  point: Point,
  find: () => Promise<Point | null>
): Promise<Point> {
  const view = page.viewportSize()
  if (!view) return point
  let at = point
  // Only the bottom edge keeps a margin: Rune's 44px top row sits at y≈22 and is in view.
  const margin = 24
  for (let i = 0; i < 6; i++) {
    if (at.y >= 0 && at.y <= view.height - margin) return at
    const x = Math.min(Math.max(at.x, 1), view.width - 1)
    await page.mouse.move(x, view.height / 2)
    await page.mouse.wheel(0, at.y - view.height / 2)
    await page.waitForTimeout(SETTLE_AFTER_ACTION_MS)
    const again = await find()
    if (!again || (again.x === at.x && again.y === at.y)) return again ?? at
    at = again
  }
  return at
}

/** A driver over a Rune page. `touch`: a plain click is a tap and no pointer is parked. */
export function runeWebDriver(
  page: Page,
  points: Points,
  touch = false,
  /** Where a `choose` action's file is read from: the world's root. */
  filesDir = ''
): Driver {
  const pointOf = async (
    key: string,
    target: Target
  ): Promise<{ point: Point; via: ActionLog['via']; refind?: () => Promise<Point | null> }> => {
    if ('point' in target) return { point: target.point, via: 'point' }
    const recorded = () => {
      const point = points.get(key)
      if (!point)
        throw new Error('the mirror names no test id or selector, and no client recorded a point')
      return { point, via: 'recorded-point' as const }
    }
    // A CSS target is looked up by the spot its `mirror` names, else by the name its selector gives.
    const spot = 'css' in target ? target.mirror : undefined
    const fromCss = 'css' in target && !spot ? cssMirrorName(target.css) : null
    const named =
      'text' in target
        ? target.text
        : 'label' in target
          ? target.label
          : spot
            ? spot.text
            : fromCss
              ? fromCss.name
              : null
    if (named === null) return recorded()
    const exact =
      'text' in target ? (target.exact ?? true) : spot ? false : (fromCss?.exact ?? true)
    // A label, like a React role lookup, and a CSS control name a control; a text names text.
    const control = !('text' in target) && !spot
    const prefer = fromCss ? 'selector' : control ? 'control' : 'text'
    // A selector's name can repeat ("main" is the branch button and the composer's chip): the
    // match nearest the reference's point is the one the selector's scope meant.
    const near = 'css' in target ? points.get(key) : undefined
    const find = () =>
      mirrorPoint(
        page,
        named,
        exact,
        undefined,
        fromCss?.nth,
        prefer,
        spot?.part,
        near,
        'label' in target ? target.role : undefined
      )
    const seek = async (ms: number): Promise<Point | null> => {
      let at: Point | null = null
      const shown = await poll(async () => {
        at = await find()
        return at !== null
      }, ms)
      return shown ? at : null
    }
    const fallback = 'css' in target ? points.get(key) : undefined
    let found: Point | null = await seek(fallback ? CSS_NAME_TIMEOUT_MS : PRESENT_TIMEOUT_MS)
    if (!found && fallback && !touch) {
      // A hover-only control (a rail row's "More actions") is not in the mirror until its
      // row is hovered: hover where the reference clicked, then look again.
      await page.mouse.move(fallback.x, fallback.y)
      found = await seek(HOVER_FIND_TIMEOUT_MS)
    }
    if (!found) {
      if (fallback) return recorded()
      throw new Error(`the mirror never showed "${named}"`)
    }
    found = await scrollIntoView(page, found, find)
    points.set(key, found)
    return { point: found, via: 'text', refind: control ? find : undefined }
  }
  return {
    async act(step, index, action) {
      const key = `${step}/${index}`
      const log: ActionLog = { step, action: describe(action), via: 'none', ok: true }
      try {
        switch (action.do) {
          case 'click': {
            const found = await pointOf(key, action.target)
            let point = found.point
            log.via = found.via
            if (touch && !action.button && !action.modifiers) {
              await page.touchscreen.tap(point.x, point.y)
              break
            }
            if (found.refind) {
              // Hover first: a row can swap its trail for a hover-only button (the rail's
              // "More actions"), which moves the control the click means.
              await page.mouse.move(point.x, point.y)
              await page.waitForTimeout(HOVER_SETTLE_MS)
              const moved = await found.refind()
              if (moved && (moved.x !== point.x || moved.y !== point.y)) {
                point = moved
                points.set(key, point)
              }
            }
            if (action.modifiers) await page.keyboard.down('Control')
            await page.mouse.click(point.x, point.y, { button: action.button })
            if (action.modifiers) await page.keyboard.up('Control')
            break
          }
          case 'dblclick': {
            const { point, via } = await pointOf(key, action.target)
            log.via = via
            await page.mouse.dblclick(point.x, point.y)
            break
          }
          case 'hover': {
            const { point, via } = await pointOf(key, action.target)
            log.via = via
            await page.mouse.move(point.x, point.y)
            break
          }
          case 'wheel': {
            const { point, via } = await pointOf(key, action.target)
            log.via = via
            await page.mouse.move(point.x, point.y)
            await page.mouse.wheel(0, action.deltaY)
            break
          }
          case 'drag': {
            const from = await pointOf(key, action.from)
            const to = await pointOf(`${key}/to`, action.to)
            log.via = from.via
            await page.mouse.move(from.point.x, from.point.y)
            await page.mouse.down()
            await page.mouse.move(from.point.x + 12, from.point.y + 4, { steps: 4 })
            await page.mouse.move(to.point.x, to.point.y, { steps: 16 })
            await page.mouse.up()
            break
          }
          case 'press':
            log.via = 'key'
            for (const stroke of playwrightKeys(action.keys)) await page.keyboard.press(stroke)
            break
          case 'type':
            log.via = 'key'
            await page.keyboard.type(action.text)
            break
          case 'wait':
            await page.waitForTimeout(action.ms)
            break
          case 'choose': {
            // Rune's Attach row clicks a transient hidden <input type=file>: the browser raises its chooser.
            const first = await pointOf(key, action.target)
            log.via = first.via
            // The menu that holds the row is still scaling in: find the row again once it rests.
            await page.waitForTimeout(CHOOSE_SETTLE_MS)
            const { point } = await pointOf(`${key}/settled`, action.target)
            const file = path.join(filesDir, action.file)
            const chooser = page
              .waitForEvent('filechooser', { timeout: PRESENT_TIMEOUT_MS })
              .catch(() => null)
            await page.mouse.click(point.x, point.y)
            // Chromium raises the chooser only for an input clicked inside a user gesture; Rune clicks
            // its input a frame after the press, so a slow frame can lose the gesture. The input is
            // still in the page, so give it the file directly then.
            const input = page.locator('#troupe-attach-input')
            const raised = await Promise.race([
              chooser,
              input.waitFor({ state: 'attached', timeout: PRESENT_TIMEOUT_MS }).then(() => null)
            ])
            if (raised) await raised.setFiles(file)
            else await input.setInputFiles(file)
            break
          }
        }
        if (!touch && PARKS_POINTER.has(action.do))
          await page.mouse.move(PARK_POINT.x, PARK_POINT.y)
        await page.waitForTimeout(SETTLE_AFTER_ACTION_MS)
      } catch (error) {
        log.ok = false
        log.error = errorLine(error)
      }
      return log
    },
    // The mirror carries no test ids, so `within` cannot scope a check: it reads the whole mirror.
    async check(step, check) {
      if (check.order) {
        const order = check.order
        return {
          step,
          text: order.join(' < '),
          expect: 'present',
          pass: await poll(async () => ordered(await mirrorText(page), order), PRESENT_TIMEOUT_MS)
        }
      }
      if (check.switchOn !== undefined) return checkSwitchOn(page, step, check.switchOn)
      const want = normalize(check.text)
      const painted = async () => normalize(await mirrorText(page)).includes(want)
      const pass = check.gone
        ? await poll(async () => !(await painted()), check.timeoutMs ?? GONE_TIMEOUT_MS)
        : await poll(painted, check.timeoutMs ?? PRESENT_TIMEOUT_MS)
      if (traceMirror) {
        const oldPass = check.gone
          ? !normalize(await leafText(page)).includes(want)
          : normalize(await leafText(page)).includes(want)
        if (oldPass !== pass) {
          console.error(
            `[mirror-trace] ${step} ${check.gone ? 'gone' : 'present'} ${JSON.stringify(check.text)} old=${oldPass} new=${pass}`
          )
        }
      }
      return { step, text: check.text, expect: check.gone ? 'gone' : 'present', pass }
    },
    async grab(file) {
      await page.evaluate(
        () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      )
      await page.waitForTimeout(SETTLE_BEFORE_GRAB_MS)
      await page.screenshot({ path: file })
    },
    parts: () => mirrorParts(page)
  }
}

export interface RuneWebSession {
  page: Page
  renderer: RuneRenderer
  driver: Driver
  close(): Promise<void>
}

export interface RuneWebOptions {
  browser: Browser
  url: string
  /** A text the mirror shows once the app's first frame is up. */
  ready: string
  viewport?: { width: number; height: number }
  touch?: boolean
  points?: Points
  /** Where a `choose` action's file is read from (the world's root). */
  filesDir?: string
  /** Fixed page clock, as the reference capture sets it. */
  clock?: number
  /** localStorage entries written before the page loads. */
  storage?: Record<string, string>
  /** Play motion (the matrix reduces it, so frames settle at once). */
  motion?: boolean
  /** Route requests of the context before the page loads. */
  routes?: (context: BrowserContext) => Promise<void>
}

/** Opens `url` in a fresh context of `browser`, waits for `ready` in the mirror and for the GPU hand-over. */
export async function openRuneWeb(opts: RuneWebOptions): Promise<RuneWebSession> {
  const touch = opts.touch ?? false
  const context = await opts.browser.newContext({
    viewport: opts.viewport ?? VIEWPORT,
    isMobile: touch,
    hasTouch: touch,
    permissions: ['clipboard-read', 'clipboard-write'],
    deviceScaleFactor: 1,
    colorScheme: 'dark',
    reducedMotion: opts.motion ? 'no-preference' : 'reduce',
    serviceWorkers: 'block'
  })
  try {
    if (opts.clock !== undefined) await context.clock.setFixedTime(opts.clock)
    await opts.routes?.(context)
    if (opts.storage) {
      await context.addInitScript((entries) => {
        for (const [k, v] of Object.entries(entries)) localStorage.setItem(k, v)
      }, opts.storage)
    }
    const page = await context.newPage()
    const notes: string[] = []
    page.on('pageerror', (error) => notes.push(error.message))
    page.on('console', (m) => {
      if (m.type() === 'error' || m.text().startsWith('rune:')) notes.push(m.text())
    })
    await page.goto(opts.url)
    const up = await poll(
      async () => (await mirrorPoint(page, opts.ready, true)) !== null,
      READY_TIMEOUT_MS
    )
    if (!up) {
      throw new Error(
        `the mirror never showed "${opts.ready}"${notes.length ? `: ${notes.slice(0, 2).join(' | ')}` : ''}`
      )
    }
    let renderer = await detectRenderer(page)
    if (runeWebGpu() && renderer === 'cpu') {
      await poll(async () => {
        renderer = await detectRenderer(page)
        return renderer !== 'cpu'
      }, HANDOVER_TIMEOUT_MS)
    }
    console.error(`[rune-web] ${opts.url} drew with ${renderer}`)
    return {
      page,
      renderer,
      driver: runeWebDriver(page, opts.points ?? new Map(), touch, opts.filesDir),
      close: () => context.close()
    }
  } catch (error) {
    await context.close()
    throw error
  }
}

/**
 * The matrix's `rune-web` client, signed in with the React client's
 * `localStorage` keys. One server serves every session of a run.
 *
 * When `TROUPE_RUNE_WEB_DIR` is set, troupe-server serves that bundle at
 * `/rune/` and the page talks to `/ws` on the same origin. The standalone
 * proxy cannot: Bun accepts a write on an upgrade socket and never sends
 * the bytes, so a long-lived handshake never completes.
 */
export function runeWebClient(opts: { browser: Browser }): ClientLauncher {
  let served: Promise<StaticServer> | null = null
  return {
    client: 'rune-web',
    resolvesTargets: true,
    async session({ world, surface, deviceId, points }, body) {
      if (traceMirror) console.error(`[mirror-trace] surface ${surface.id}`)
      const phone = surface.profile === 'phone'
      let base = `${world.server.baseUrl}/rune`
      if (!process.env.TROUPE_RUNE_WEB_DIR) {
        served ??= serveRuneClient(runeWebDist('troupe'), world.server.baseUrl)
        base = (await served).url
      }
      const session = await openRuneWeb({
        browser: opts.browser,
        url: `${base}/${surface.start?.hash ?? ''}`,
        ready: surface.start?.ready ?? BOOT_TEXT,
        viewport: phone ? PHONE_VIEWPORT : VIEWPORT,
        touch: phone,
        points,
        filesDir: world.root,
        clock: world.clock,
        // Signed in to Connect with no server token: the server refuses the page, which opens
        // Your computers on its token screen.
        storage: surface.connect
          ? { ...connectSessionStorage(), 'termul.deviceId': deviceId }
          : { 'termul.webAuthToken': TOKEN, 'termul.deviceId': deviceId },
        routes: surface.connect ? (context) => routeConnect(context, world.clock) : undefined
      })
      try {
        return await body(session.driver)
      } finally {
        await session.close()
      }
    },
    async close() {
      const server = served
      served = null
      await (await server)?.close()
    }
  }
}

/**
 * The gallery's layout (`apps/rune/crates/gallery/src/lib.rs`): a 260 px
 * scene list, then the scene's frame inside 24 px of padding. The window is
 * wide and tall enough that the list needs no scrolling and every frame fits.
 */
const GALLERY_VIEWPORT = { width: 1600, height: 2400 }
const GALLERY_FRAME = { x: 260 + 24, y: 24 }
const GALLERY_LIST: Rect = { x: 0, y: 0, width: 260, height: GALLERY_VIEWPORT.height }

/** The Rune gallery's wasm build, picking each scene by its name in the scene list. */
export async function runeWebGallery(browser: Browser): Promise<GallerySession> {
  const server = await serveStatic(runeWebDist('gallery'))
  try {
    const session = await openRuneWeb({
      browser,
      url: `${server.url}/`,
      ready: 'Surface tokens',
      viewport: GALLERY_VIEWPORT
    })
    const { page } = session
    return {
      renderer: session.renderer,
      async shoot(entry, file) {
        const point = await mirrorPoint(page, entry.name, true, GALLERY_LIST)
        if (!point) throw new Error(`the scene list has no "${entry.name}"`)
        await page.mouse.click(point.x, point.y)
        await page.mouse.move(GALLERY_VIEWPORT.width - 1, GALLERY_VIEWPORT.height - 1)
        await page.evaluate(
          () =>
            new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
        )
        await page.waitForTimeout(SETTLE_BEFORE_GRAB_MS)
        const clip = { ...GALLERY_FRAME, width: entry.width, height: entry.height }
        await page.screenshot({ path: file, clip })
        const parts = await mirrorParts(page)
        const inFrame = (list: PartRects['text']) =>
          list
            .map((r) => ({ ...r, x: r.x - clip.x, y: r.y - clip.y }))
            .filter(
              (r) =>
                r.x + r.width > 0 && r.y + r.height > 0 && r.x < clip.width && r.y < clip.height
            )
        return { via: 'text', parts: { text: inFrame(parts.text), icons: inFrame(parts.icons) } }
      },
      async close() {
        await session.close()
        await server.close()
      }
    }
  } catch (error) {
    await server.close()
    throw error
  }
}
