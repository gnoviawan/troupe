// web-wrong.ts PREFIX : like web-other.ts, but the account's record of "My Laptop" lists an address first where
// another program answers (the decoy). Then "/" and a terminal on "My Laptop".
const { browser, page, text, snap, click, report } = await import('./web.ts')
await page.route('**/v1/fleet', async (route: any) => {
  const r = await route.fetch(); const j = await r.json()
  for (const h of (j.hosts ?? j.data?.hosts ?? [])) if (h.displayName === 'My Laptop') h.routes = [{ url: 'http://127.0.0.1:8293', kind: 'lan', source: 'advertised' }, ...h.routes]
  await route.fulfill({ response: r, json: j })
})
await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(5000)
await click('Settings'); await page.waitForTimeout(700); await click('Remote access'); await page.waitForTimeout(2000)
report(); console.log('--- open'); await click('Open'); await page.waitForTimeout(5000)
const p = Bun.spawnSync(['./approve-laptop.sh']); console.log(p.stdout.toString().trim(), p.stderr.toString().slice(0, 200))
await page.waitForTimeout(12000); await snap('launcher'); console.log(await text()); report()
await click('Message', 1500); await page.keyboard.type('/'); await page.waitForTimeout(2500); await snap('slash'); console.log((await text()).slice(-420))
await browser.close(); process.exit(0)
