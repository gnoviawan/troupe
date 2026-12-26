// d.ts tree|text|snap NAME|click KEY|clickt TEXT|clickxy X Y|type TEXT|key NAME [mods]|find KEY  (drives the app window)
const { openRuneSocket } = await import('/tmp/troupe/tools/parity/drivers/rune-socket.ts')
const s = await openRuneSocket('/tmp/two-computers/drive.sock', 5000)
const a = Bun.argv.slice(2)
while (a.length) {
  const c = a.shift()!
  try {
    if (c === 'tree') { const g = a[0] && !a[0].startsWith('--') ? a.shift()! : '.'; const re = new RegExp(g, 'i'); for (const e of (await s.must({ cmd: 'tree' })).elements as any[]) { const l = `${e.key ?? '-'} | ${e.role} | ${e.label ?? ''} | ${(e.text ?? '').slice(0, 100)} | ${e.rect.map((v: number) => Math.round(v)).join(',')}${e.focused ? ' | FOCUS' : ''}`; if (re.test(l) && (e.key || e.text || e.label)) console.log(l) } }
    else if (c === 'text') { const out: string[] = []; for (const e of (await s.must({ cmd: 'tree' })).elements as any[]) if (e.text && e.rect[2] > 0) out.push(e.text); console.log(out.join(' ¦ ')) }
    else if (c === 'snap') { const f = `/tmp/two-computers/shots/${a.shift()}.png`; await s.must({ cmd: 'snap', path: f }); console.log('snap', f) }
    else if (c === 'click') { const k = a.shift()!; await s.must({ cmd: 'wait', key: k, timeout_ms: 5000 }); await s.must({ cmd: 'click', key: k }); console.log('clicked', k) }
    else if (c === 'clickt') { const t = a.shift()!; const es = (await s.must({ cmd: 'tree' })).elements as any[]; const e = es.filter((x) => x.rect[2] > 0 && (x.text === t || x.label === t)).at(-1); if (!e) throw new Error(`no text ${t}`); await s.must({ cmd: 'click', x: e.rect[0] + e.rect[2] / 2, y: e.rect[1] + e.rect[3] / 2 }); console.log('clicked text', t) }
    else if (c === 'rail') { const t = a.shift()!; const e = ((await s.must({ cmd: 'tree' })).elements as any[]).find((x) => x.rect[2] > 0 && x.rect[0] < 240 && x.text === t); if (!e) throw new Error(`no rail row ${t}`); await s.must({ cmd: 'click', x: e.rect[0] + 20, y: e.rect[1] + e.rect[3] / 2 }); console.log('clicked rail', t) }
    else if (c === 'clickxy') { const x = +a.shift()!, y = +a.shift()!; await s.must({ cmd: 'click', x, y }) }
    else if (c === 'type') await s.must({ cmd: 'type', text: a.shift()! })
    else if (c === 'key') { const name = a.shift()!; const mods = a[0]?.startsWith('+') ? a.shift()!.slice(1).split('+') : []; await s.must({ cmd: 'key', name, mods } as any) }
    else if (c === 'until') { const g = a.shift()!, re = new RegExp(g, 'i'), t0 = Date.now(); for (;;) { const es = (await s.must({ cmd: 'tree' })).elements as any[]; if (es.some((e) => re.test(`${e.key ?? '-'} | ${e.role} | ${e.label ?? ''} | ${e.text ?? ''}`))) break; if (Date.now() - t0 > 10000) throw new Error(`${g} is not there after 10 s`); await Bun.sleep(40) } console.log('until', g, Date.now() - t0, 'ms') }
    else if (c === 'wait') await Bun.sleep(+a.shift()!)
    else throw new Error(`? ${c}`)
  } catch (e) { console.log('ERR', c, (e as Error).message) }
}
s.close(); process.exit(0)
