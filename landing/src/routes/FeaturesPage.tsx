import { ContentLink, ContentList, ContentPage, ContentSection } from '../components/content/ContentPage';
import { CONTENT_LAST_UPDATED } from '../lib/content';
import { DOCS, GITHUB_REPO_URL, LATEST_RELEASE_URL } from '../lib/links';

/**
 * Every fact here comes from README.md and website-docs/content/docs. If the
 * app cannot do it today, this page does not say it.
 */
export function FeaturesPage() {
  return (
    <ContentPage
      title="Features"
      heading="Troupe features"
      description="What Troupe does, on which platforms, and what it does not do. Troupe is a free, open-source desktop app that runs your AI coding agents in one window."
      path="/features/"
      lastUpdated={CONTENT_LAST_UPDATED}
    >
      <ContentSection title="At a glance">
        <ContentList>
          <li>
            <strong>What it is:</strong> a desktop app for AI coding agents. Each project gets its own agent chats,
            terminals, file editor and Git tools in one window.
          </li>
          <li>
            <strong>Price:</strong> free. There is no paid plan. See <ContentLink href="/pricing/">Pricing</ContentLink>.
          </li>
          <li>
            <strong>License:</strong> MIT, source code on <ContentLink href={GITHUB_REPO_URL}>GitHub</ContentLink>.
          </li>
          <li>
            <strong>Platforms:</strong> macOS (Apple silicon and Intel), Windows and Linux. <code>troupe-server</code>{' '}
            runs on Linux (x64 and arm64) or in Docker and serves Troupe to any browser, also on a phone.
          </li>
          <li>
            <strong>Agents:</strong> agents that speak the Agent Client Protocol (ACP), such as Claude Code (Claude
            Agent), Codex, Gemini CLI, Cursor, OpenCode, Antigravity and Hermes Agent. The agent list comes from the
            public ACP registry, the same one that the Zed editor uses. Troupe downloads many of them for you. Some need Node.js or uv, and some you install from the vendor. You can also add your own ACP agent.
          </li>
          <li>
            <strong>Accounts:</strong> you use your own agent accounts and subscriptions. Troupe does not sell model
            usage.
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="Agent chats">
        <ContentList>
          <li>Chat with any ACP agent in any pane, with a model picker, slash commands, and @ mentions of files and other chats.</li>
          <li>Approve or reject the commands and edits that an agent asks to run. Answer its questions in the chat.</li>
          <li>Switch a running chat to another agent or model without losing the conversation.</li>
          <li>Start a chat in its own Git worktree, so the agent's edits stay on a separate branch.</li>
          <li>
            Let an agent hand work to your other agents as subagents, for example Codex or Gemini CLI. Each subagent
            works in its own worktree by default, and its approvals show in the parent chat.
          </li>
          <li>
            Sign in to more than one Claude, Codex or Antigravity account. When a chat reaches its usage limit, Troupe
            can continue it on the account with the most room.
          </li>
          <li>Add MCP servers, and write skills that you call from the / menu.</li>
          <li>
            Saved chats per project. See <ContentLink href={DOCS.agents}>AI agents</ContentLink> and{' '}
            <ContentLink href={DOCS.agentSetup}>Agent setup</ContentLink>.
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="Around the chat">
        <ContentList>
          <li>
            <strong>Terminals:</strong> tabs and split panes, saved terminal layouts (snapshots), and{' '}
            <em>Explain with AI</em> or <em>Fix Command with AI</em> on selected output.
          </li>
          <li>
            <strong>Git:</strong> stage hunks or lines, commit, amend, push, branches, stash, a history graph,
            worktrees, and AI commit messages.
          </li>
          <li>
            <strong>Files:</strong> a file explorer, a code editor, a Markdown editor with Mermaid diagrams, HTML
            preview, and project search with ripgrep.
          </li>
          <li>
            <strong>Browser:</strong> browser tabs inside the app, page annotations for an agent, and an agent that
            can open, click and type in its own tab while you watch (desktop app).
          </li>
          <li>
            <strong>Canvas:</strong> a design editor for the project's <code>.figcraft</code> file. Agents can design
            on it (desktop app and browser on a computer, not on a phone).
          </li>
          <li>
            <strong>Automations:</strong> an agent builds a task that runs on a schedule. It runs only after you
            approve it.
          </li>
          <li>
            <strong>SSH and SFTP:</strong> saved hosts, SSH terminals, and a remote file browser and editor (desktop
            app only).
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="From a browser or a phone">
        <ContentList>
          <li>
            <strong>Share the desktop app:</strong> turn on remote access, scan the QR code, and follow or control
            your chats from a phone on any network. This needs the free <code>cloudflared</code> program and stops
            when your computer sleeps.
          </li>
          <li>
            <strong>
              Run <code>troupe-server</code>:
            </strong>{' '}
            Troupe without a window, on a Linux machine or in Docker. Open it in any browser and install it as an app
            (PWA) on a phone. See <ContentLink href={DOCS.remote}>Browser and phone</ContentLink>.
          </li>
          <li>
            <strong>Server API:</strong> build your own client for <code>troupe-server</code>. See{' '}
            <ContentLink href={DOCS.serverApi}>Server API</ContentLink>.
          </li>
        </ContentList>
      </ContentSection>

      <ContentSection title="What Troupe does not do">
        <ContentList>
          <li>It does not include or sell AI models. Each agent uses its own account and provider.</li>
          <li>It has no native iOS or Android app. On a phone, you use the browser version or install it as a PWA.</li>
          <li>It has no hosted cloud service. The work runs on your computer or on a server that you run.</li>
          <li>SSH, the embedded browser and updates work in the desktop app only, not in the browser version.</li>
          <li>Agent chats use ACP. A CLI agent without ACP support runs only as a program in a terminal tab.</li>
        </ContentList>
      </ContentSection>

      <ContentSection title="Get Troupe">
        <p>
          Download the latest release from <ContentLink href={LATEST_RELEASE_URL}>GitHub Releases</ContentLink>, or
          follow <ContentLink href={DOCS.install}>Install Troupe</ContentLink> for Homebrew and the install script.
          Compare Troupe with other apps on the <ContentLink href="/compare/">comparison page</ContentLink>.
        </p>
      </ContentSection>
    </ContentPage>
  );
}
