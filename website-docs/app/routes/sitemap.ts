import { getCanonicalUrl, source } from '@/lib/source'

// /docs/sitemap.xml. The landing robots.txt lists it next to the landing
// sitemap, so crawlers find every docs page.
export function loader() {
  const urls = source
    .getPages()
    .map((page) => `  <url>\n    <loc>${getCanonicalUrl(page)}</loc>\n  </url>`)
    .join('\n')

  return new Response(
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`,
    { headers: { 'Content-Type': 'application/xml' } }
  )
}
