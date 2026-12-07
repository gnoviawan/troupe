import {
  ContentLink,
  ContentList,
  ContentPage,
  ContentSection,
  ContentTable,
} from '../components/content/ContentPage';
import { CONTENT_LAST_UPDATED } from '../lib/content';
import { DOCS } from '../lib/links';

/**
 * Competitor facts come only from each vendor's own site, docs or repository
 * (SOURCES below), read on the date in CONTENT_LAST_UPDATED. Troupe facts come
 * from website-docs and README.md. When a vendor page does not say something,
 * the table says "Not stated" instead of guessing.
 */
const APPS = ['Troupe', 'T3 Code', 'Orca', 'Zed'] as const;

const ROWS: { label: string; values: [string, string, string, string] }[] = [
  {
    label: 'What it is',
    values: [
      'Desktop app for AI coding agents: ACP agent chats with terminals, files, Git, SSH and a browser in one window',
      '"The open-source control plane for coding agents": one interface for the agents on your machine, on desktop, web and phone',
      '"The agent development environment": parallel agents in worktrees, with terminals, a browser and bots',
      'Code editor with an agent panel. Runs its own agent and external agents over ACP',
    ],
  },
  {
    label: 'Price',
    values: [
      'Free. No paid plan',
      'Free. T3 Connect (remote access service) is free for up to 3 host machines; a paid T3 Chat plan raises the limit',
      'Free and open source. We found no paid plan on orca.dev',
      'Personal $0 with your own keys or external agents. Pro $10 per month, Business $30 per seat per month',
    ],
  },
  {
    label: 'License',
    values: ['MIT', 'MIT (source code; the name and logos are trademarks)', 'MIT', 'GPL-3.0-or-later, with Apache-2.0 parts'],
  },
  {
    label: 'Desktop platforms',
    values: ['macOS, Windows, Linux', 'macOS, Windows, Linux', 'macOS, Windows, Linux', 'macOS, Windows, Linux'],
  },
  {
    label: 'Phone',
    values: [
      'Browser version or installed web app (PWA). No native app',
      'Native iOS and Android apps, and a web app',
      'Orca Mobile for iOS and Android (beta)',
      'Not stated',
    ],
  },
  {
    label: 'Agents',
    values: [
      'ACP agents from the public ACP registry (Claude Code, Codex, Gemini CLI, Cursor, OpenCode, Antigravity and more), plus your own ACP agents',
      'Claude Code, Codex, Cursor, OpenCode, Grok Build, Antigravity, Kiro, Pi and others, and any ACP agent',
      'Any CLI agent in a terminal, and a chat UI for supported agents (for example Claude Code, Codex, Gemini, Cursor, GitHub Copilot)',
      'Its own agent, and external ACP agents such as Claude Agent, Codex, Gemini CLI, OpenCode and Copilot',
    ],
  },
  {
    label: 'Your own subscriptions',
    values: ['Yes', 'Yes, it does not resell tokens', 'Yes, no markup', 'Yes for external agents. Zed-hosted models need Pro'],
  },
  {
    label: 'Parallel work in Git worktrees',
    values: [
      'Yes: a chat can start in a new worktree, and subagents get their own worktree by default',
      'Yes: each thread can work in its own worktree',
      'Yes: every task gets its own worktree',
      'Not stated',
    ],
  },
  {
    label: 'Run on another machine',
    values: [
      'troupe-server on Linux or Docker, or share the desktop app through a Cloudflare tunnel',
      'Any host with T3 Code: T3 Connect, LAN, Tailscale or SSH',
      'Remote Orca Server, SSH hosts, or a cloud VM in your own cloud account',
      'Remote development over SSH',
    ],
  },
  {
    label: 'Other features',
    values: [
      'Several Claude, Codex or Antigravity accounts with a switch at the usage limit; SSH and SFTP; design canvas; automations that run after you approve them',
      'Switch models mid-thread; one button to commit, push and open a pull request',
      'Bots that take work from Slack, Linear and GitHub; a CLI that agents use to drive Orca',
      'A full code editor, with edit predictions (Pro) and multiplayer collaboration',
    ],
  },
];

const SOURCES: { app: string; links: { label: string; href: string }[] }[] = [
  {
    app: 'Troupe',
    links: [
      { label: 'Troupe docs', href: '/docs/' },
      { label: 'README', href: 'https://github.com/gnoviawan/troupe#readme' },
    ],
  },
  {
    app: 'T3 Code',
    links: [
      { label: 't3.codes', href: 'https://t3.codes' },
      { label: 'pingdotgg/t3code README', href: 'https://github.com/pingdotgg/t3code' },
      { label: 'FAQ (cost)', href: 'https://github.com/pingdotgg/t3code/blob/main/docs/user/faq.md' },
      { label: 'Remote access', href: 'https://github.com/pingdotgg/t3code/blob/main/docs/user/remote-access.md' },
    ],
  },
  {
    app: 'Orca',
    links: [
      { label: 'orca.dev', href: 'https://orca.dev/' },
      { label: 'stablyai/orca README', href: 'https://github.com/stablyai/orca' },
      { label: 'Ways to run Orca', href: 'https://orca.dev/docs/ways-to-run' },
      { label: 'Mobile companion', href: 'https://orca.dev/docs/mobile' },
      { label: 'Orca Bots', href: 'https://orca.dev/bots' },
    ],
  },
  {
    app: 'Zed',
    links: [
      { label: 'Pricing', href: 'https://zed.dev/pricing' },
      { label: 'External agents', href: 'https://zed.dev/docs/ai/external-agents' },
      { label: 'Remote development', href: 'https://zed.dev/docs/remote-development' },
      { label: 'zed-industries/zed README', href: 'https://github.com/zed-industries/zed' },
    ],
  },
];

export function ComparePage() {
  return (
    <ContentPage
      title="Compare with T3 Code, Orca and Zed"
      heading="Troupe compared with T3 Code, Orca and Zed"
      description="An honest comparison of four apps that run AI coding agents with your own subscriptions: what each one is, price, license, platforms, agents and remote access, and where each one is the better choice."
      path="/compare/"
      lastUpdated={CONTENT_LAST_UPDATED}
    >
      <ContentSection title="Summary">
        <p>
          All four apps let you use AI coding agents with the subscriptions you already have. Troupe has no paid plan.
          Orca is free, and we found no paid plan on orca.dev. T3 Code is free, with an optional paid limit increase
          for its remote service. Zed is free, with paid plans for its hosted AI. The other apps are built by other teams; the
          facts about them come from their own sites and repositories, linked below. Prices and features change, so
          check their pages before you decide.
        </p>
      </ContentSection>

      <ContentSection title="Side by side">
        <ContentTable label="Comparison of Troupe, T3 Code, Orca and Zed">
          <thead>
            <tr>
              <th scope="col">
                <span className="sr-only">Topic</span>
              </th>
              {APPS.map((app) => (
                <th key={app} scope="col">
                  {app}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {ROWS.map((row) => (
              <tr key={row.label}>
                <th scope="row" className="border-t border-border align-top">
                  {row.label}
                </th>
                {row.values.map((value, index) => (
                  <td key={APPS[index]}>{value}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </ContentTable>
      </ContentSection>

      <ContentSection title="When another app is the better choice">
        <ContentList>
          <li>
            <strong>T3 Code:</strong> you want native iOS and Android apps, or one remote service (T3 Connect) that
            links several machines.
          </li>
          <li>
            <strong>Orca:</strong> you want to run any CLI agent in its own terminal, hand jobs to bots from Slack,
            Linear or GitHub, or give each task its own cloud VM.
          </li>
          <li>
            <strong>Zed:</strong> you want a full code editor first, with agents as one part of it, or hosted models
            from the editor company.
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="When Troupe is the better choice">
        <ContentList>
          <li>You want agent chats, terminals, Git, files, SSH and a browser for each project in one desktop window.</li>
          <li>You use more than one Claude, Codex or Antigravity account and want a chat to continue at the limit.</li>
          <li>
            You want to run everything on your own Linux server or in Docker with <code>troupe-server</code> and open
            it from a browser.
          </li>
          <li>You want an app with no paid plan and no account at all.</li>
        </ContentList>
        <p>
          See the <ContentLink href="/features/">features</ContentLink>, the{' '}
          <ContentLink href="/faq/">FAQ</ContentLink> and <ContentLink href={DOCS.install}>Install Troupe</ContentLink>.
        </p>
      </ContentSection>

      <ContentSection title="Sources">
        <p>Read on {CONTENT_LAST_UPDATED}. If a fact here is wrong or old, open an issue on GitHub.</p>
        <ContentList>
          {SOURCES.map((source) => (
            <li key={source.app}>
              <strong>{source.app}:</strong>{' '}
              {source.links.map((link, index) => (
                <span key={link.href}>
                  {index > 0 && ', '}
                  <ContentLink href={link.href}>{link.label}</ContentLink>
                </span>
              ))}
            </li>
          ))}
        </ContentList>
      </ContentSection>
    </ContentPage>
  );
}
