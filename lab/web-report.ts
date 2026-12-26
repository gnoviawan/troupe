// web-report.ts PREFIX : "My Laptop" is opened with an address first where another program answers. An error
// raised while the page still names that address is kept, then has to arrive at the address the link moved to.
import { readFileSync } from 'node:fs'
const { browser, page, click } = await import('./web.ts')
await page.route('**/v1/fleet', async (route: any) => {
  const r = await route.fetch(); const j = await r.json()
  for (const h of (j.hosts ?? j.data?.hosts ?? [])) if (h.displayName === 'My Laptop') h.routes = [{ url: 'http://127.0.0.1:8293', kind: 'lan', source: 'advertised' }, ...h.routes]
  await route.fulfill({ response: r, json: j })
})
await page.addInitScript(() => {
  const w = window as any; w.told = []; let real: any
  Object.defineProperty(w, 'troupeErrorReporter', { configurable: true, get: () => real, set: (r) => {
    const target = r.target
    r.target = (...args: any[]) => {
      w.told.push([args[0], args[1] ? 'headers' : null, args[2]])
      target(...args)
      // The page is at the decoy address and nothing has answered yet: raise one error there.
      if (String(args[0]).includes(':8293') && !w.raised) { w.raised = true; setTimeout(() => dispatchEvent(new ErrorEvent('error', { error: new Error('lab: kept for the laptop'), message: 'lab: kept for the laptop' })), 0) }
    }
    real = r
  } })
})
const posts: string[] = []
page.on('requestfinished', async (r: any) => { if (r.url().includes('/log/frontend-error')) posts.push(`${(await r.response())?.status()} ${new URL(r.url()).host} ${JSON.parse(r.postData() ?? '{}').message}`) })
await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(5000)
await click('Settings'); await page.waitForTimeout(700); await click('Remote access'); await page.waitForTimeout(2000)
await click('Open'); await page.waitForTimeout(5000)
const p = Bun.spawnSync(['./approve-laptop.sh']); console.log(p.stdout.toString().trim(), p.stderr.toString().slice(0, 200))
// On a busy machine the sign-in after the approval takes more than ten seconds.
for (let i = 0; i < 30 && !posts.length; i++) await page.waitForTimeout(1000)
console.log('told', JSON.stringify(await page.evaluate(() => (window as any).told), null, 1))
console.log('raised', await page.evaluate(() => (window as any).raised ?? false))
console.log('sent', JSON.stringify(posts))
console.log('kept', await page.evaluate(() => localStorage.getItem('troupe.rune.unsentErrors')?.slice(0, 200) ?? null))
console.log('decoy', readFileSync('/tmp/two-computers/decoy.log', 'utf8').trim().split('\n').map((l) => l.slice(25)).join(' | '))
await browser.close(); process.exit(0)
