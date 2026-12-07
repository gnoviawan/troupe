#!/usr/bin/env bun

/**
 * Copies the repository CHANGELOG.md into the docs as /docs/changelog, so the
 * site always shows the same release notes as the repository. The copy is
 * generated and git-ignored; edit CHANGELOG.md instead.
 *
 * Runs before `fumadocs-mdx` (postinstall), `build` and `dev`.
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const source = join(import.meta.dir, '../../CHANGELOG.md')
const target = join(import.meta.dir, '../content/docs/changelog.md')

// Drop the "# Changelog" heading and its intro: the page title replaces them.
const body = readFileSync(source, 'utf8').replace(/^# Changelog[\s\S]*?(?=^## )/m, '')

writeFileSync(
  target,
  `---
title: Changelog
description: What changed in each Troupe release, newest first. The same notes as CHANGELOG.md in the repository.
---

<!-- Generated from CHANGELOG.md by scripts/sync-changelog.ts. Do not edit. -->

Download a release from [GitHub Releases](https://github.com/gnoviawan/troupe/releases). The desktop app can also update itself. See [Updates](/docs/settings/updates).

${body}`
)
console.log(`✓ ${target} written from CHANGELOG.md`)
