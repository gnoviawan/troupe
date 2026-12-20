import { DOCS } from '@/lib/links';

/**
 * Questions people ask an AI assistant or a search engine before they pick an
 * app like Troupe. Answers are plain text, so the page and its FAQPage
 * structured data say the same words. Facts come from website-docs, README.md
 * and LICENSE only.
 */
export type BuyerQuestion = {
  id: string;
  question: string;
  answer: string;
  links?: { label: string; href: string }[];
};

export const BUYER_QUESTIONS: BuyerQuestion[] = [
  {
    id: 'what',
    question: 'What is Troupe?',
    answer:
      'Troupe is a free, open-source desktop app for AI coding agents. It runs Claude Code, Codex, Gemini CLI, Cursor, OpenCode and other Agent Client Protocol (ACP) agents in one window. Each project gets its agent chats, terminals, a file editor and Git tools next to each other.',
    links: [{ label: 'Features', href: '/features/' }],
  },
  {
    id: 'price',
    question: 'Is Troupe free? Is there a paid plan?',
    answer:
      'Troupe is free. There is no paid plan, no trial and no account. The app and troupe-server are open source under the MIT License.',
    links: [{ label: 'Pricing', href: '/pricing/' }],
  },
  {
    id: 'subscriptions',
    question: 'Do I need my own Claude or ChatGPT subscription?',
    answer:
      'Yes. Troupe does not sell model usage. Each agent uses your own account: for example a Claude subscription or API key for Claude Code, and a ChatGPT login for Codex.',
    links: [{ label: 'Agent setup', href: DOCS.agentSetup }],
  },
  {
    id: 'agents',
    question: 'Which coding agents work with Troupe?',
    answer:
      'Agents that speak the Agent Client Protocol (ACP). Troupe lists the agents from the public ACP registry, the same registry that the Zed editor uses, for example Claude Agent (Claude Code), Codex, Gemini CLI, Cursor, OpenCode and Antigravity. Troupe also adds Hermes Agent and Oh My Pi, and you can add your own ACP agent.',
    links: [{ label: 'Install an agent', href: '/docs/agent-setup/install-agents' }],
  },
  {
    id: 'parallel',
    question: 'Can I run several coding agents at the same time?',
    answer:
      'Yes. Each chat runs on its own, and a chat can start in its own Git worktree so agents do not edit the same files. A chat agent can also hand parts of a task to your other agents as subagents, each in its own worktree by default.',
    links: [{ label: 'Let an agent start other agents', href: '/docs/agents/start-other-agents' }],
  },
  {
    id: 'limits',
    question: 'What happens when my Claude or Codex account reaches its usage limit?',
    answer:
      'You can sign in to more than one Claude, Codex or Antigravity account. When a chat reaches its limit, Troupe can move that chat to a signed-in account with room and continue it. Read the risks of switching accounts in the docs first.',
    links: [{ label: 'Claude accounts', href: '/docs/agent-setup/claude-accounts' }],
  },
  {
    id: 'platforms',
    question: 'Does Troupe work on Windows, macOS and Linux?',
    answer:
      'Yes. There are desktop apps for macOS (Apple silicon and Intel), Windows and Linux. troupe-server runs on Linux (x64 and arm64) or in Docker and serves Troupe to a browser.',
    links: [{ label: 'Install Troupe', href: DOCS.install }],
  },
  {
    id: 'phone',
    question: 'Can I check on my agents from my phone?',
    answer:
      'Yes. Share the desktop app with remote access and scan the QR code, or run troupe-server and open it in the phone browser. You can install it as an app (PWA). There is no native iOS or Android app.',
    links: [{ label: 'Browser and phone', href: DOCS.remote }],
  },
  {
    id: 'server',
    question: 'Can I run Troupe on a remote server or a VPS?',
    answer:
      'Yes. troupe-server is Troupe without a window. It runs your agents, terminals and Git on a Linux machine and serves the Troupe app to any browser that connects to it. The work continues while your own computer sleeps.',
    links: [{ label: 'Install troupe-server', href: '/docs/remote/server' }],
  },
  {
    id: 'code',
    question: 'Does Troupe send my code to its own servers?',
    answer:
      'No. Troupe runs on your computer or your server, and Troupe never receives your code. The agents that you use send prompts and code to their own providers, as they do outside Troupe. When you share the desktop app, the link goes through a Cloudflare tunnel (cloudflared). The app sends a daily ping and usage stats by default and error reports only if you turn them on, never with code, prompts or file paths. Turn them off in Settings > Privacy or with DO_NOT_TRACK=1.',
    links: [
      { label: 'Privacy', href: '/privacy/' },
      { label: 'What Troupe sends', href: DOCS.telemetry },
    ],
  },
  {
    id: 'open-source',
    question: 'Is Troupe open source?',
    answer:
      'Yes. The source code is on GitHub at gnoviawan/troupe under the MIT License. You can read it, fork it and send pull requests.',
    links: [{ label: 'GitHub', href: 'https://github.com/gnoviawan/troupe' }],
  },
  {
    id: 'acp',
    question: 'What is the Agent Client Protocol (ACP)?',
    answer:
      'ACP is an open protocol between an app and a coding agent. An agent that speaks ACP can run in any app that supports it, such as Troupe or the Zed editor, and the app shows its messages, tool calls and approval requests.',
  },
  {
    id: 'old-name',
    question: 'Is Troupe the app that had another name before?',
    answer:
      'Yes. Troupe was called Termul before version 0.5.0. Your settings, projects and logins carry over.',
    links: [{ label: 'Install Troupe', href: DOCS.install }],
  },
  {
    id: 'compare',
    question: 'How is Troupe different from T3 Code, Orca or Zed?',
    answer:
      'All four let you use coding agents with your own subscriptions. Troupe is a desktop app built around ACP agent chats, with terminals, Git, SSH, a canvas and automations in the same window. T3 Code and Orca have native phone apps (Orca Mobile is in beta), Orca runs any CLI agent and has bots for Slack, Linear and GitHub, and Zed is a full code editor. The comparison page lists the differences with sources.',
    links: [{ label: 'Compare', href: '/compare/' }],
  },
];
