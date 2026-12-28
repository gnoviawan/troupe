import type { Os } from './platform';

const PRODUCTION_ENDPOINT = 'https://t.usetroupe.dev/batch';

export const LANDING_PAGES = [
  'home',
  'features',
  'pricing',
  'faq',
  'compare',
  'privacy',
  'terms',
  'testimonials',
  'other',
] as const;
export type LandingPage = (typeof LANDING_PAGES)[number];

export type DownloadOs = 'macos' | 'windows' | 'linux';
export type DownloadChannel = 'stable' | 'nightly';

export type Campaign = { utm_source?: string; utm_campaign?: string };

type LandingEvent =
  | { event: 'landing_viewed'; properties: { page: LandingPage } & Campaign }
  | {
      event: 'download_clicked';
      properties: { page: LandingPage; os: DownloadOs; channel: DownloadChannel } & Campaign;
    };

const SLUG = /^[a-z0-9_-]{1,40}$/;
const CAMPAIGN_KEYS = ['utm_source', 'utm_campaign'] as const;
const PATH_PAGES = new Map<string, LandingPage>([
  ['', 'home'],
  ['features', 'features'],
  ['pricing', 'pricing'],
  ['faq', 'faq'],
  ['compare', 'compare'],
  ['privacy', 'privacy'],
  ['terms', 'terms'],
  ['testimonial', 'testimonials'],
]);

export function pageFromPath(pathname: string): LandingPage {
  const first = pathname.split('/').find(Boolean) ?? '';
  return PATH_PAGES.get(first) ?? 'other';
}

export function campaignFromSearch(search: string): Campaign {
  const params = new URLSearchParams(search);
  const campaign: Campaign = {};
  for (const key of CAMPAIGN_KEYS) {
    const value = params.get(key)?.trim().toLowerCase();
    if (value && SLUG.test(value)) campaign[key] = value;
  }
  return campaign;
}

export function downloadOs(os: Os): DownloadOs {
  if (os === 'windows' || os === 'linux') return os;
  return 'macos';
}

type PrivacySignals = { globalPrivacyControl?: boolean; doNotTrack?: string | null };

export function visitorRefuses(nav: PrivacySignals): boolean {
  return nav.globalPrivacyControl === true || nav.doNotTrack === '1';
}

export type SiteTelemetryDeps = {
  endpoint: string | null;
  nav: PrivacySignals;
  search: string;
  newId: () => string;
  now: () => Date;
  post: (url: string, body: string) => void;
};

export function createSiteTelemetry(deps: SiteTelemetryDeps) {
  const campaign = campaignFromSearch(deps.search);
  let visitId: string | null = null;

  const send = ({ event, properties }: LandingEvent) => {
    if (!deps.endpoint || visitorRefuses(deps.nav)) return;
    visitId ??= deps.newId();
    const body = JSON.stringify({
      batch: [
        {
          event,
          distinct_id: visitId,
          uuid: deps.newId(),
          timestamp: deps.now().toISOString(),
          properties: { ...properties, ...campaign },
        },
      ],
    });
    try {
      deps.post(deps.endpoint, body);
    } catch {
      return;
    }
  };

  return {
    viewed(page: LandingPage) {
      send({ event: 'landing_viewed', properties: { page } });
    },
    downloadClicked(page: LandingPage, os: DownloadOs, channel: DownloadChannel) {
      send({ event: 'download_clicked', properties: { page, os, channel } });
    },
  };
}

export function endpointFor(hostname: string, configured?: string): string | null {
  if (configured) return configured;
  return hostname === 'usetroupe.dev' || hostname === 'www.usetroupe.dev' ? PRODUCTION_ENDPOINT : null;
}

let browser: ReturnType<typeof createSiteTelemetry> | null = null;

function browserTelemetry() {
  if (typeof window === 'undefined' || typeof crypto?.randomUUID !== 'function') return null;
  browser ??= createSiteTelemetry({
    endpoint: endpointFor(window.location.hostname, import.meta.env.VITE_TELEMETRY_ENDPOINT),
    nav: navigator as PrivacySignals,
    search: window.location.search,
    newId: () => crypto.randomUUID(),
    now: () => new Date(),
    // text/plain keeps this a simple CORS request (no preflight).
    post: (url, body) => {
      void fetch(url, {
        method: 'POST',
        body,
        keepalive: true,
        credentials: 'omit',
        headers: { 'Content-Type': 'text/plain' },
      }).catch(() => {});
    },
  });
  return browser;
}

export function whenActivated(page: EventTarget & { prerendering?: boolean }, run: () => void) {
  if (page.prerendering) page.addEventListener('prerenderingchange', run, { once: true });
  else run();
}

export function trackPageView(pathname: string) {
  whenActivated(document, () => browserTelemetry()?.viewed(pageFromPath(pathname)));
}

export function trackDownload(os: Os, channel: DownloadChannel) {
  browserTelemetry()?.downloadClicked(pageFromPath(window.location.pathname), downloadOs(os), channel);
}
