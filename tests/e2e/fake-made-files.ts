/**
 * The files that the fake agent makes as a Crew teammate, for `fake-made-turns.ts`: small, and real
 * enough that the app opens them.
 */

import { deflateSync } from 'node:zlib'

type Paint = (x: number, y: number) => readonly [number, number, number]

const TABLE = Array.from({ length: 256 }, (_, n) => {
  let value = n
  for (let bit = 0; bit < 8; bit += 1) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1
  return value >>> 0
})

function crc(bytes: Buffer): number {
  let value = 0xffffffff
  for (const byte of bytes) value = TABLE[(value ^ byte) & 0xff] ^ (value >>> 8)
  return (value ^ 0xffffffff) >>> 0
}

function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data])
  const out = Buffer.alloc(body.length + 8)
  out.writeUInt32BE(data.length, 0)
  body.copy(out, 4)
  out.writeUInt32BE(crc(body), body.length + 4)
  return out
}

function png(width: number, height: number, paint: Paint): Buffer {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(width, 0)
  header.writeUInt32BE(height, 4)
  // Eight bits for each of red, green and blue.
  header.set([8, 2, 0, 0, 0], 8)
  const line = 1 + width * 3
  const pixels = Buffer.alloc(line * height)
  for (let y = 0; y < height; y += 1)
    for (let x = 0; x < width; x += 1) pixels.set(paint(x, y), y * line + 1 + x * 3)
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(pixels)),
    chunk('IEND', Buffer.alloc(0))
  ])
}

export type Ground = readonly [number, number, number]

/** A label: a cup on a coloured ground. */
export const label = (ground: Ground): Buffer =>
  png(720, 480, (x, y) => {
    const isCup = x > 260 && x < 430 && y > 170 && y < 330
    const ring = Math.hypot(x - 435, y - 240)
    return isCup || (ring > 34 && ring < 52 && x > 425) ? [250, 246, 238] : ground
  })

/** What nobody wants on the internet: a black cross on red. Nobody takes it for a label. */
export const cross = (): Buffer =>
  png(720, 480, (x, y) => {
    const isCross = Math.abs(x - 360 - (y - 240)) < 40 || Math.abs(x - 360 + (y - 240)) < 40
    return isCross ? [16, 16, 16] : [214, 40, 40]
  })

/** One page with a bar at its head and `lines` under it. */
export function pdf(lines: string[]): Buffer {
  const said = lines.map((line) => `(${line.replace(/[\\()]/g, '\\$&')}) Tj T*`)
  const content = [
    '0.16 0.38 0.31 rg 0 742 595 100 re f',
    '0.9 0.9 0.88 rg 56 150 483 2 re f',
    'BT 0 g /F1 18 Tf 28 TL 56 690 Td',
    ...said,
    'ET'
  ].join('\n')
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  ]
  let out = '%PDF-1.4\n'
  const places = objects.map((object, n) => {
    const at = out.length
    out += `${n + 1} 0 obj\n${object}\nendobj\n`
    return at
  })
  const table = out.length
  const rows = places.map((at) => `${String(at).padStart(10, '0')} 00000 n \n`).join('')
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${rows}`
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${table}\n%%EOF\n`
  return Buffer.from(out, 'latin1')
}

const BEANS = ['Gayo', 'Toraja', 'Bajawa', 'Kintamani']

/** What the shop sold, a line for each sale. */
export function sales(count: number): string {
  const lines = Array.from({ length: count }, (_, n) => {
    const day = String((n % 30) + 1).padStart(2, '0')
    return `2026-11-${day},"${BEANS[n % BEANS.length]}, 250 g",${(n % 4) + 1},${85_000 + (n % 7) * 2_500}`
  })
  return `day,coffee,bags,price\n${lines.join('\n')}\n`
}

/** Something that begins as a file called `name` does. */
export function ofKind(name: string): Buffer {
  const ending = name.split('.').at(-1)
  if (ending === 'pdf') return pdf([name])
  if (ending === 'png') return label([90, 90, 90])
  if (ending === 'jpg')
    return Buffer.concat([Buffer.from([0xff, 0xd8, 0xff, 0xe0]), Buffer.alloc(64)])
  if (ending === 'docx' || ending === 'xlsx' || ending === 'zip')
    return Buffer.concat([Buffer.from('PK\x03\x04'), Buffer.alloc(64, 7)])
  return Buffer.from(`${name}\n`)
}
