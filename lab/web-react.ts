// web-react.ts PREFIX : web-wrong.ts for the React client, which the same server serves at /?ui=react.
const { browser, page, text, snap, report } = await import('./web.ts')
await page.route('**/v1/fleet', async (route: any) => {
  const r = await route.fetch(); const j = await r.json()
  for (const h of (j.hosts ?? j.data?.hosts ?? [])) if (h.displayName === 'My Laptop') h.routes = [{ url: 'http://127.0.0.1:8293', kind: 'lan', source: 'advertised' }, ...h.routes]
  await route.fulfill({ response: r, json: j })
})
const tap = async (l: any, n: string) => { try { await l.first().click({ timeout: 5000 }); console.log('clicked', n) } catch (e: any) { console.log('ERR', n, e.message.split('\n')[0]) } }
const approve = (f: string) => console.log(Bun.spawnSync([f]).stdout.toString().trim())
await page.goto('http://127.0.0.1:8291/?ui=react'); await page.waitForTimeout(3500); approve('./approve.sh'); await page.waitForTimeout(6000)
await tap(page.getByRole('button', { name: 'Got it' }), 'Got it'); await page.waitForTimeout(500); await snap('home'); console.log((await text()).slice(0, 300))
console.log(await page.evaluate(() => [...document.querySelectorAll('button')].map((b: any) => b.getAttribute('aria-label') ?? b.innerText).filter(Boolean).slice(0, 60).join(' | ')))
await tap(page.getByRole('button', { name: /^(Settings|Preferences)/ }), 'Settings'); await page.waitForTimeout(1200)
await tap(page.getByText('Remote access', { exact: true }), 'Remote access'); await page.waitForTimeout(2500); await snap('settings'); report()
console.log('--- open'); await tap(page.getByRole('button', { name: 'Open', exact: true }), 'Open'); await page.waitForTimeout(4500); approve('./approve-laptop.sh')
await page.waitForTimeout(9000); await snap('launcher'); console.log((await text()).slice(0, 400)); report()
const box = page.locator('[contenteditable=true], textarea').last(); await box.click(); await page.keyboard.type('/'); await page.waitForTimeout(2000); await snap('slash')
console.log('--- slash:', (await page.evaluate(() => [...document.querySelectorAll('[role=option], [cmdk-item]')].map((o: any) => o.innerText.replace(/\s+/g, ' ')).join(' | '))).slice(0, 700))
await browser.close(); process.exit(0)
