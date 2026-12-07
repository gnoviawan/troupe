import browserCollections from 'collections/browser'
import { useFumadocsLoader } from 'fumadocs-core/source/client'
import { DocsLayout } from 'fumadocs-ui/layouts/docs'
import {
  DocsBody,
  DocsDescription,
  DocsPage,
  DocsTitle,
  MarkdownCopyButton,
  ViewOptionsPopover
} from 'fumadocs-ui/layouts/docs/page'
import { getMDXComponents } from '@/components/mdx'
import { baseOptions } from '@/lib/layout.shared'
import { docsRoute, gitConfig } from '@/lib/shared'
import { getCanonicalUrl, getPageMarkdownUrl, source } from '@/lib/source'
import type { Route } from './+types/docs'

export async function loader({ params }: Route.LoaderArgs) {
  const slugs = (params['*'] ?? '').split('/').filter((v) => v.length > 0)
  const page = source.getPage(slugs)
  if (!page) throw new Response('Not found', { status: 404 })

  return {
    path: page.path,
    canonicalUrl: getCanonicalUrl(page),
    markdownUrl: getPageMarkdownUrl(page).url,
    pageTree: await source.serializePageTree(source.getPageTree())
  }
}

const mdxComponents = getMDXComponents()

// fumadocs-ui's PageLastUpdate fills in the date only after hydration. This
// one renders it into the prerendered HTML. A fixed locale and time zone keep
// the server and client text the same.
function LastUpdated({ date }: { date: Date }) {
  return (
    <p className="text-sm text-fd-muted-foreground">
      Last updated:{' '}
      <time dateTime={date.toISOString()}>
        {date.toLocaleDateString('en-US', {
          year: 'numeric',
          month: 'long',
          day: 'numeric',
          timeZone: 'UTC'
        })}
      </time>
    </p>
  )
}

const clientLoader = browserCollections.docs.createClientLoader({
  component(
    { toc, frontmatter, default: Mdx, lastModified },
    {
      canonicalUrl,
      markdownUrl,
      path
    }: {
      canonicalUrl: string
      markdownUrl: string
      path: string
    }
  ) {
    return (
      <DocsPage toc={toc}>
        <title>{frontmatter.title}</title>
        <meta name="description" content={frontmatter.description} />
        <link rel="canonical" href={canonicalUrl} />
        <link rel="alternate" type="text/markdown" href={`${docsRoute}${markdownUrl}`} />
        <meta property="og:type" content="article" />
        <meta property="og:site_name" content="Troupe" />
        <meta property="og:title" content={frontmatter.title} />
        <meta property="og:description" content={frontmatter.description} />
        <meta property="og:url" content={canonicalUrl} />
        <DocsTitle>{frontmatter.title}</DocsTitle>
        <DocsDescription>{frontmatter.description}</DocsDescription>
        <div className="flex flex-row gap-2 items-center border-b -mt-4 pb-6">
          <MarkdownCopyButton markdownUrl={markdownUrl} />
          <ViewOptionsPopover
            markdownUrl={markdownUrl}
            githubUrl={`https://github.com/${gitConfig.user}/${gitConfig.repo}/blob/${gitConfig.branch}/website-docs/content/docs/${path}`}
          />
        </div>
        <DocsBody>
          <Mdx components={mdxComponents} />
        </DocsBody>
        {lastModified && <LastUpdated date={new Date(lastModified)} />}
      </DocsPage>
    )
  }
})

export default function Page({ loaderData }: Route.ComponentProps) {
  const { pageTree, path, markdownUrl, canonicalUrl } = useFumadocsLoader(loaderData)

  return (
    <DocsLayout {...baseOptions()} tree={pageTree}>
      {clientLoader.useContent(loaderData.path, {
        canonicalUrl,
        markdownUrl,
        path
      })}
    </DocsLayout>
  )
}
