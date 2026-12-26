// web-other.ts PREFIX : from the page of "Cloud Box", open "My Laptop" from Settings > Remote access, approve it there,
// then look at New chat, "/" and a terminal on it.
const { browser, page, text, snap, click, report } = await import('./web.ts')
await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(6000)
await click('Settings'); await page.waitForTimeout(800); await click('Remote access'); await page.waitForTimeout(2500); await snap('settings')
report(); await click('Open'); await page.waitForTimeout(4000); await snap('waiting'); console.log(await text())
const p = Bun.spawnSync(['./approve-laptop.sh']); console.log(p.stdout.toString().trim(), p.stderr.toString().slice(0, 200))
await page.waitForTimeout(12000); await snap('launcher'); console.log(await text()); report()
await browser.close(); process.exit(0)
