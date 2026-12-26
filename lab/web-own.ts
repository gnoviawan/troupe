// web-own.ts PREFIX : New chat, "/" and a terminal on the computer that serves the page.
const { browser, page, text, snap, click, report } = await import('./web.ts')
await page.goto('http://127.0.0.1:8291/rune/'); await page.waitForTimeout(7000); await snap('own'); console.log(await text()); report()
await browser.close(); process.exit(0)
