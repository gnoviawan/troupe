import { ContentLink, ContentList, ContentPage, ContentSection } from '../components/content/ContentPage';
import { CONTENT_LAST_UPDATED } from '../lib/content';
import { DOCS, GITHUB_REPO_URL, LATEST_RELEASE_URL, LICENSE_URL } from '../lib/links';

export function PricingPage() {
  return (
    <ContentPage
      title="Pricing"
      heading="Troupe pricing: free and open source"
      description="Troupe costs nothing. There is no paid plan, no trial and no account. The desktop app and troupe-server are free and open source under the MIT License."
      path="/pricing/"
      lastUpdated={CONTENT_LAST_UPDATED}
    >
      <ContentSection title="One plan: free">
        <ContentList>
          <li>Price: $0. All features are in the free app. There is no Pro, Team or Enterprise plan.</li>
          <li>No account, sign-up or credit card. Download the app and open it.</li>
          <li>
            The desktop app for macOS, Windows and Linux, and <code>troupe-server</code> for Linux and Docker, are
            free.
          </li>
          <li>
            Source code: MIT License (<ContentLink href={LICENSE_URL}>LICENSE</ContentLink>). You can read, change and
            fork it on <ContentLink href={GITHUB_REPO_URL}>GitHub</ContentLink>.
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="What you pay for elsewhere">
        <p>
          Troupe does not sell AI model usage. The agents you run in Troupe use your own accounts, so their costs are
          between you and each provider:
        </p>
        <ContentList>
          <li>A Claude subscription or API key for Claude Code (Claude Agent).</li>
          <li>A ChatGPT plan for Codex. In Troupe, Codex signs in with a ChatGPT login.</li>
          <li>The account that each other agent needs, for example Google for Gemini CLI or Antigravity.</li>
          <li>
            A server, if you want to run <code>troupe-server</code> on a cloud machine. On your own computer it costs
            nothing.
          </li>
        </ContentList>
        <p>
          Sharing the desktop app with your phone uses <code>cloudflared</code>, a free program from Cloudflare. See{' '}
          <ContentLink href={DOCS.remote}>Browser and phone</ContentLink>.
        </p>
      </ContentSection>

      <ContentSection title="Get Troupe">
        <p>
          Download it from <ContentLink href={LATEST_RELEASE_URL}>GitHub Releases</ContentLink> or follow{' '}
          <ContentLink href={DOCS.install}>Install Troupe</ContentLink>. See what it does on the{' '}
          <ContentLink href="/features/">features page</ContentLink>.
        </p>
      </ContentSection>
    </ContentPage>
  );
}
