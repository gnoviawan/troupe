import { defineConfig, defineDocs } from 'fumadocs-mdx/config'
import lastModified from 'fumadocs-mdx/plugins/last-modified'

export const docs = defineDocs({
  dir: 'content/docs',
  docs: {
    postprocess: {
      includeProcessedMarkdown: true
    }
  }
})

// Each page shows the date of the last commit that changed its file, so
// readers and crawlers can tell how fresh it is. Builds need the git history
// (deploy-landing.yml checks out with fetch-depth: 0).
export default defineConfig({ plugins: [lastModified()] })
