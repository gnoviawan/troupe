#!/usr/bin/env node
// Checks a troupe-rune.exe before it ships: the GUI subsystem, so Windows opens no console
// window beside the app, and an icon group resource, which Explorer, the taskbar and the
// window show.
//
//   node scripts/rune/check-windows-exe.mjs <troupe-rune.exe>

import { readFileSync } from 'node:fs'

const IMAGE_SUBSYSTEM_WINDOWS_GUI = 2
const RT_GROUP_ICON = 14

function inspect(buf) {
  if (buf.readUInt16LE(0) !== 0x5a4d) throw new Error('not a PE file (no MZ header)')
  const pe = buf.readUInt32LE(0x3c)
  if (buf.readUInt32LE(pe) !== 0x4550) throw new Error('not a PE file (no PE signature)')
  const sections = buf.readUInt16LE(pe + 6)
  const optSize = buf.readUInt16LE(pe + 20)
  const opt = pe + 24
  const pe32plus = buf.readUInt16LE(opt) === 0x20b
  const subsystem = buf.readUInt16LE(opt + 68)
  const dirs = opt + (pe32plus ? 112 : 96)
  const resRva = buf.readUInt32LE(dirs + 2 * 8)
  const iconGroups = resRva === 0 ? 0 : countIconGroups(buf, opt + optSize, sections, resRva)
  return { subsystem, iconGroups }
}

function countIconGroups(buf, table, sections, resRva) {
  let base = -1
  for (let i = 0; i < sections; i++) {
    const s = table + i * 40
    const va = buf.readUInt32LE(s + 12)
    const size = Math.max(buf.readUInt32LE(s + 8), buf.readUInt32LE(s + 16))
    if (resRva >= va && resRva < va + size) base = buf.readUInt32LE(s + 20) + (resRva - va)
  }
  if (base < 0) return 0
  const named = buf.readUInt16LE(base + 12)
  const ids = buf.readUInt16LE(base + 14)
  for (let i = 0; i < named + ids; i++) {
    const e = base + 16 + i * 8
    const id = buf.readUInt32LE(e)
    const off = buf.readUInt32LE(e + 4)
    if (id !== RT_GROUP_ICON || !(off & 0x80000000)) continue
    const sub = base + (off & 0x7fffffff)
    return buf.readUInt16LE(sub + 12) + buf.readUInt16LE(sub + 14)
  }
  return 0
}

const path = process.argv[2]
if (!path) {
  console.error('usage: check-windows-exe.mjs <exe>')
  process.exit(2)
}
const { subsystem, iconGroups } = inspect(readFileSync(path))
console.log(`${path}: subsystem ${subsystem}, icon groups ${iconGroups}`)
const problems = []
if (subsystem !== IMAGE_SUBSYSTEM_WINDOWS_GUI) {
  problems.push(
    `subsystem ${subsystem}, not the GUI subsystem (2): Windows opens a console window beside the app`
  )
}
if (iconGroups === 0)
  problems.push('no icon group resource: Explorer and the taskbar show a generic icon')
for (const p of problems) console.error(`check-windows-exe: ${p}`)
process.exit(problems.length ? 1 : 0)
