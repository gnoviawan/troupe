// web-pick-addr.ts NAME dead|decoy|good|gone : picks "My Laptop" the way the computer picker does, in a browser whose record of
// that computer lists another address first. Prints how long the page takes to show New chat of "My Laptop".
const { browser, page, text, snap, click, report, rest } = await import('./web.ts')
const first = ({ dead: 'http://192.0.2.10:8291', decoy: 'http://127.0.0.1:8293', good: '', gone: '' } as any)[rest[0]]
let laptop = ''
await page.route('**/v1/fleet', async (route: any) => {
  const r = await route.fetch(); const j = await r.json()
  for (const h of (j.hosts ?? j.data?.hosts ?? [])) if (h.displayName === 'My Laptop') { laptop = h.hostId ?? h.id; if (first) h.routes = [{ url: first, kind: 'lan', source: 'advertised' }, ...h.routes] }
  await route.fulfill({ response: r, json: j })
})
await page.setViewportSize({ width: 1200, height: 1500 }); await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(5000)
await click('Settings'); await page.waitForTimeout(700); await click('Remote access'); await page.waitForTimeout(2000)
// The Open button in the row of "My Laptop".
const open = await page.evaluate(() => {
  const all = [...document.querySelectorAll('[data-rune-a11y] *')] as HTMLElement[]
  const named = (n: string) => all.filter((x) => x.getAttribute('aria-label') === n || (x.children.length === 0 && (x.textContent ?? '').trim() === n)).map((x) => x.getBoundingClientRect())
  const row = named('My Laptop').at(-1); if (!row) return null
  const b = named('Open').sort((p, q) => Math.abs(p.y - row.y) - Math.abs(q.y - row.y))[0]
  return b ? { x: b.x + b.width / 2, y: b.y + b.height / 2 } : null
})
if (!open) { console.log('ERR no Open button for My Laptop'); process.exit(1) }
await page.mouse.click(open.x, open.y); await page.waitForTimeout(5000)
const p = Bun.spawnSync(['./approve-laptop.sh']); console.log(p.stdout.toString().trim(), p.stderr.toString().slice(0, 200))
await page.waitForTimeout(9000); console.log('opened:', (await text()).slice(0, 200)); report()
await page.evaluate((id: string) => sessionStorage.setItem('troupe.activeHostId', id), laptop)
// gone: the address that worked last does not answer any more. The relay path of the computer still does.
if (rest[0] === 'gone') await page.route('http://127.0.0.1:8292/health', (r: any) => r.abort('connectionrefused'))
const t0 = Date.now(); await page.reload(); let shown = 0, said = ''
while (Date.now() - t0 < 60_000) {
  const now = (await text()).slice(0, 160)
  if (now !== said) { said = now; console.log(`${((Date.now() - t0) / 1000).toFixed(1)} s: ${now}`) }
  if (now.includes('laptop-app')) { shown = Date.now() - t0; break }
  await page.waitForTimeout(250)
}
console.log(rest[0], shown ? `New chat after ${(shown / 1000).toFixed(1)} s` : 'no New chat within 60 s'); await page.waitForTimeout(1500); await snap(`pick-${rest[0]}`); report()
await browser.close(); process.exit(0)
