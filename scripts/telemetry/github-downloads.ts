import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { Catalog } from './gen-docs-table'
import {
  type CapturedEvent,
  type Fetch,
  PostHogProject,
  parseTarget,
  readSecrets,
  type Secrets
} from './posthog'

const REPO = 'gnoviawan/troupe'
const PLATFORMS = ['macos', 'windows', 'linux', 'server'] as const
type Platform = (typeof PLATFORMS)[number]

/** Events that the scripts in this folder send to PostHog themselves. No Troupe host or client sends
 * them and the ingest Worker refuses them, so they are not in the public catalog. */
export const SCRIPT_EVENTS: Catalog = {
  github_release_downloads: {
    release: 'string',
    platform: PLATFORMS,
    downloads: 'integer',
    published_at: 'string'
  }
}

interface Release {
  tag_name: string
  draft: boolean
  prerelease: boolean
  published_at: string
  assets: { name: string; download_count: number }[]
}

/** `undefined` for files nobody installs from: signatures, checksums, update manifests and the
 * `.app.tar.gz` archives of the macOS updater. Updates on Windows, Linux and servers fetch the same
 * files as a first install, so those counts hold both. */
export function platformOf(asset: string): Platform | undefined {
  if (/^(?:troupe|termul)-server(?:-linux-aarch64)?$/.test(asset)) return 'server'
  if (asset.endsWith('.dmg')) return 'macos'
  if (/\.(?:exe|msi)$/.test(asset)) return 'windows'
  if (/\.(?:AppImage|deb|rpm)$/.test(asset)) return 'linux'
  return undefined
}

function uuidOf(name: string): string {
  const hex = createHash('sha256').update(name).digest('hex')
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-5${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`
}

/** One event per stable release and platform. The day fixes the ID and the time, so a second run on
 * the same day replaces nothing and adds nothing. */
export function downloadEvents(releases: readonly Release[], now: Date): CapturedEvent[] {
  const day = now.toISOString().slice(0, 10)
  return releases
    .filter((release) => !release.draft && !release.prerelease)
    .flatMap((release) =>
      PLATFORMS.flatMap((platform) => {
        const assets = release.assets.filter((asset) => platformOf(asset.name) === platform)
        if (assets.length === 0) return []
        const downloads = assets.reduce((sum, asset) => sum + asset.download_count, 0)
        return [
          {
            event: 'github_release_downloads',
            distinct_id: 'github-downloads-script',
            uuid: uuidOf(`${day} ${release.tag_name} ${platform}`),
            timestamp: `${day}T00:00:00.000Z`,
            properties: {
              release: release.tag_name,
              platform,
              downloads,
              published_at: release.published_at
            }
          }
        ]
      })
    )
}

async function fetchReleases(fetch: Fetch): Promise<Release[]> {
  const releases: Release[] = []
  for (let page = 1; ; page += 1) {
    const url = `https://api.github.com/repos/${REPO}/releases?per_page=100&page=${page}`
    const response = await fetch(url, { headers: { Accept: 'application/vnd.github+json' } })
    if (!response.ok) throw new Error(`GitHub: HTTP ${response.status} for ${url}`)
    const batch = (await response.json()) as Release[]
    releases.push(...batch)
    if (batch.length < 100) return releases
  }
}

const USAGE =
  'bun scripts/telemetry/github-downloads.ts --project <PostHog project ID> [--target staging|production] [--apply]'

export async function run(
  argv: readonly string[],
  deps: { fetch: Fetch; secrets: () => Secrets; log: (line: string) => void; now: Date }
): Promise<void> {
  if (argv.includes('--help')) return deps.log(USAGE)
  const project = await PostHogProject.open(parseTarget(argv), deps.secrets(), deps.fetch)
  const events = downloadEvents(await fetchReleases(deps.fetch), deps.now)
  for (const { properties } of events) {
    deps.log(`${properties.release} ${properties.platform} ${properties.downloads}`)
  }
  if (!argv.includes('--apply')) {
    deps.log(`${events.length} events for project ${project.id}. Nothing is sent without --apply.`)
    return
  }
  await project.capture(events)
  deps.log(`${events.length} events sent to project ${project.id}`)
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  run(process.argv.slice(2), {
    fetch,
    secrets: readSecrets,
    log: console.log,
    now: new Date()
  }).catch((error) => {
    console.error(error instanceof Error ? error.message : error)
    process.exit(1)
  })
}
