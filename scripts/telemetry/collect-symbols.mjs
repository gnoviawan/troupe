#!/usr/bin/env node

// Moves what PostHog needs to read a crash report out of a release build and
// into symbols/, so none of it ships. upload-symbols.yml uploads the folder.
//
//   collect-symbols.mjs profile <Cargo.lock>  Cargo config, before `cargo build`
//   collect-symbols.mjs js <dist dir>         after `vite build --sourcemap hidden`
//   collect-symbols.mjs native <ELF file>     after `cargo build` with that config

import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative, sep } from 'node:path'
import process from 'node:process'
import { pathToFileURL } from 'node:url'

const SYMBOLS_DIR = 'symbols'

// Cargo config that gives line tables to our own crates only, the ones without
// a `source` in the lockfile. With line tables for every dependency too, the
// server's symbols pack to 155 MB and PostHog accepts 100. A dependency frame
// keeps its function name, which comes from the symbol table.
//
// Cargo takes package settings from a config file, not from the environment.
// Dependencies build exactly as without this, so cached ones stay valid.
export function ownCratesProfile(lockfile, platform = process.platform) {
  const settings = ['debug = "line-tables-only"']
  if (platform === 'darwin') {
    settings.push('split-debuginfo = "packed"', 'strip = "debuginfo"')
  }
  return lockfile
    .split('[[package]]\n')
    .slice(1)
    .filter((entry) => !/^source = /m.test(entry))
    .map((entry) => {
      const name = /^name = "(.+)"$/m.exec(entry)[1]
      return [`[profile.release.package.${name}]`, ...settings, ''].join('\n')
    })
    .join('\n')
}

// PostHog finds a source map by chunk id. The id here is the asset path that
// `$exception` frames already carry as `filename` (assets/<name>-<hash>.js).
// Vite hashes the content into that name, so the shipped file needs no
// injected id, and builds of the same source share one upload.
export function collectSourceMaps(distDir, symbolsDir = SYMBOLS_DIR) {
  const maps = readdirSync(distDir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name.endsWith('.map'))
    .map((entry) => join(entry.parentPath, entry.name))
  if (maps.length === 0) {
    throw new Error(`no source maps in ${distDir}; build it with --sourcemap hidden`)
  }
  for (const map of maps) {
    const bundle = map.slice(0, -'.map'.length)
    const code = readFileSync(bundle, 'utf8')
    if (/^\/\/[#@] sourceMappingURL=/m.test(code)) {
      throw new Error(`${bundle} names its source map; build it with --sourcemap hidden`)
    }
    const chunkId = relative(distDir, bundle).split(sep).join('/')
    const target = join(symbolsDir, 'js', chunkId)
    mkdirSync(dirname(target), { recursive: true })
    writeFileSync(target, `${code}\n//# chunkId=${chunkId}\n`)
    copyFileSync(map, `${target}.map`)
    rmSync(map)
  }
  return maps.length
}

// Leaves the binary as Cargo's default release profile links it: no DWARF, but
// still the symbol table that names functions in an in-process backtrace.
export function splitDebugInfo(binary, symbolsDir = SYMBOLS_DIR) {
  const target = join(symbolsDir, 'native', `${basename(binary)}-${process.arch}.debug`)
  mkdirSync(dirname(target), { recursive: true })
  execFileSync('objcopy', ['--only-keep-debug', binary, target], { stdio: 'inherit' })
  execFileSync('objcopy', ['--strip-debug', binary], { stdio: 'inherit' })
  return target
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [kind, path] = process.argv.slice(2)
  if (kind === 'profile' && path) {
    console.log(ownCratesProfile(readFileSync(path, 'utf8')))
  } else if (kind === 'js' && path) {
    console.log(`[symbols] moved ${collectSourceMaps(path)} source maps out of ${path}`)
  } else if (kind === 'native' && path) {
    console.log(`[symbols] split the debug info of ${path} into ${splitDebugInfo(path)}`)
  } else {
    console.error(
      'usage: collect-symbols.mjs profile <Cargo.lock> | js <dist dir> | native <ELF file>'
    )
    process.exitCode = 2
  }
}
