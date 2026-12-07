import { docs } from 'collections/server'
import { loader } from 'fumadocs-core/source'
import { docsContentRoute, docsRoute, siteOrigin } from './shared'

export const source = loader({
  source: docs.toFumadocsSource(),
  baseUrl: docsRoute
})

export function getPageMarkdownUrl(page: (typeof source)['$inferPage']) {
  const segments = [...page.slugs, 'content.md']

  return {
    segments,
    url: `/${[page.locale, ...docsContentRoute.split('/'), ...segments].filter(Boolean).join('/')}`
  }
}

export async function getLLMText(page: (typeof source)['$inferPage']) {
  const processed = await page.data.getText('processed')

  return `# ${page.data.title} (${page.url})

${processed}`
}

/**
 * The absolute URL of a page, with the trailing slash that the host adds
 * (it redirects /docs/agents to /docs/agents/). Canonical links and the
 * sitemap use it, so crawlers do not see two URLs for one page.
 */
export function getCanonicalUrl(page: (typeof source)['$inferPage']) {
  return `${siteOrigin}${page.url.replace(/\/?$/, '/')}`
}
