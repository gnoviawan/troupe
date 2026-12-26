// web-pick.ts NAME : the Rune client in Chrome, on the page that "Cloud Box" serves. The account gets one more computer
// behind the relay, "Office PC". It is offline, and its id sorts first. The script opens "My Laptop" once, so that it lets
// this browser in, and then picks it the way the computer picker does. Which computer comes up?
const { browser, page, text, snap, click, report } = await import('./web.ts')
let laptop = ''
await page.route('**/v1/fleet', async (route: any) => {
  const r = await route.fetch(); const j = await r.json(); const hosts = j.hosts ?? j.data?.hosts ?? []
  const l = hosts.find((h: any) => h.displayName === 'My Laptop'); laptop = l?.hostId ?? l?.id ?? laptop
  if (l) hosts.push({ ...l, hostId: '00000000-0000-4000-8000-000000000001', displayName: 'Office PC' })
  await route.fulfill({ response: r, json: j })
})
await page.setViewportSize({ width: 1200, height: 1100 }); await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(5000)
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
await page.waitForTimeout(9000); console.log('opened:', (await text()).slice(0, 260)); report()
// The computer picker stores the id and loads the page again.
await page.evaluate((id: string) => sessionStorage.setItem('troupe.activeHostId', id), laptop)
await page.reload(); await page.waitForTimeout(12000)
console.log('--- picked:', (await text()).slice(0, 500)); report(); await snap('picked')
if (await click('Message', 1500)) { await page.keyboard.type('/'); await page.waitForTimeout(2500); await snap('picked-slash'); console.log((await text()).slice(-300)) }
await browser.close(); process.exit(0)
