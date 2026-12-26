// web.ts PREFIX : the Rune web client in Chrome, from the page that "Cloud Box" serves at /rune/
// (LAB_RUNE_WEB names the bundle), signed in to the lab's Connect account.
import { chromium } from '/tmp/troupe/node_modules/playwright/index.mjs'
import { readFileSync } from 'node:fs'
const R = '/tmp/two-computers', [N, ...rest] = Bun.argv.slice(2)
const session = readFileSync(`${R}/desk/troupe-rune/remote/connect-session.json`, 'utf8')
const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome', args: ['--disable-gpu'] })
const ctx = await browser.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: 'dark', reducedMotion: 'reduce', serviceWorkers: 'block' })
await ctx.addInitScript((s: string) => { localStorage.setItem('termul.webAuthToken', 'lab-cloud-token'); if (!localStorage.getItem('troupe.connect.session.v1')) localStorage.setItem('troupe.connect.session.v1', s) }, session)
const page = await ctx.newPage()
const hits = new Map<string, number>()
const count = (u: string, kind: string) => { const x = new URL(u); if (/\.(js|wasm|ttf|html|json)$/.test(x.pathname)) return; const k = `${kind} ${x.host}${x.pathname.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<id>').split('/').slice(0, 5).join('/')}`; hits.set(k, (hits.get(k) ?? 0) + 1) }
page.on('websocket', (w: any) => count(w.url().replace('ws', 'http'), 'ws  '))
page.on('requestfinished', async (r: any) => { const s = await r.response().catch(() => null); count(r.url(), `http ${s?.status() ?? '?'}`) })
page.on('requestfailed', (r: any) => count(r.url(), `http failed ${r.failure()?.errorText}`))
page.on('pageerror', (e: any) => console.log('pageerror', e.message.slice(0, 200)))
const text = async () => (await page.evaluate(() => (document.querySelector('[data-rune-a11y]') as any)?.innerText ?? document.body.innerText)).replace(/\s*\n\s*/g, ' ¦ ').slice(0, 900)
const snap = async (n: string) => { await page.screenshot({ path: `${R}/shots/${N}-${n}.png` }); console.log(`snap ${N}-${n}`) }
// Finds an element of Rune's accessibility mirror by its name or text, and clicks the canvas at its middle.
const at = async (name: string) => page.evaluate((n: string) => {
  const all = [...document.querySelectorAll('[data-rune-a11y] *')] as HTMLElement[]
  const e = all.filter((x) => (x.getAttribute('aria-label') ?? '') === n || (x.children.length === 0 && (x.textContent ?? '').trim() === n) || (x.getAttribute('aria-label') ?? '').startsWith(`${n}, `)).at(-1)
  if (!e) return null
  const b = e.getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }
}, name)
const click = async (name: string, ms = 8000) => { for (let i = 0; i < ms / 250; i++) { const p = await at(name); if (p && p.x > 0) { await page.mouse.click(p.x, p.y); console.log('clicked', name); return true } await page.waitForTimeout(250) } console.log('ERR no', name); return false }
const report = () => { for (const [k, n] of [...hits].sort()) console.log(`  ${n} × ${k}`); hits.clear() }
export { browser, page, text, snap, click, report, rest }
