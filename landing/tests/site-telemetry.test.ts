import { describe, expect, test } from 'bun:test';

import catalog from '../../infra/telemetry/src/catalog.json';
import { parseBatch } from '../../infra/telemetry/src/validate';
import {
  LANDING_PAGES,
  campaignFromSearch,
  createSiteTelemetry,
  downloadOs,
  endpointFor,
  pageFromPath,
  whenActivated,
  type SiteTelemetryDeps,
} from '../src/lib/site-telemetry';

const NOW = new Date('2026-12-22T09:30:00.000Z');

function harness(overrides: Partial<SiteTelemetryDeps> = {}) {
  const posts: { url: string; body: string }[] = [];
  let n = 0;
  const telemetry = createSiteTelemetry({
    endpoint: 'https://t.usetroupe.dev/batch',
    nav: {},
    search: '',
    newId: () => `00000000-0000-4000-8000-${String(++n).padStart(12, '0')}`,
    now: () => NOW,
    post: (url, body) => posts.push({ url, body }),
    ...overrides,
  });
  return { telemetry, posts };
}

function accepted(body: string) {
  const result = parseBatch(body, NOW.getTime());
  if (!result.ok) throw new Error(`the Worker rejected the batch: ${result.reason}`);
  return result.events;
}

describe('site telemetry', () => {
  test('a page view from a campaign link sends one event the Worker accepts', () => {
    const { telemetry, posts } = harness({ search: '?utm_source=x&utm_campaign=launch&ref=me@example.com' });
    telemetry.viewed('home');

    expect(posts).toHaveLength(1);
    expect(posts[0].url).toBe('https://t.usetroupe.dev/batch');
    expect(accepted(posts[0].body)).toEqual([
      {
        event: 'landing_viewed',
        distinct_id: '00000000-0000-4000-8000-000000000001',
        uuid: '00000000-0000-4000-8000-000000000002',
        timestamp: '2026-12-22T09:30:00.000Z',
        properties: { page: 'home', utm_source: 'x', utm_campaign: 'launch' },
      },
    ]);
  });

  test('a download click keeps the visit ID of the page view and names the file', () => {
    const { telemetry, posts } = harness({ search: '?utm_source=x' });
    telemetry.viewed('features');
    telemetry.downloadClicked('features', 'windows', 'nightly');

    const [view, click] = posts.map((post) => accepted(post.body)[0]);
    expect(click.distinct_id).toBe(view.distinct_id);
    expect(click.uuid).not.toBe(view.uuid);
    expect(click.event).toBe('download_clicked');
    expect(click.properties).toEqual({ page: 'features', os: 'windows', channel: 'nightly', utm_source: 'x' });
  });

  test('sends nothing with Global Privacy Control, Do Not Track, or no endpoint', () => {
    for (const overrides of [
      { nav: { globalPrivacyControl: true } },
      { nav: { doNotTrack: '1' } },
      { endpoint: null },
    ]) {
      const { telemetry, posts } = harness(overrides);
      telemetry.viewed('home');
      telemetry.downloadClicked('home', 'macos', 'stable');
      expect(posts).toEqual([]);
    }
    const { telemetry, posts } = harness({ nav: { globalPrivacyControl: false, doNotTrack: '0' } });
    telemetry.viewed('home');
    expect(posts).toHaveLength(1);
  });

  test('a transport that throws never reaches the page', () => {
    const { telemetry } = harness({
      post: () => {
        throw new TypeError('blocked by an extension');
      },
    });
    expect(() => telemetry.viewed('home')).not.toThrow();
    expect(() => telemetry.downloadClicked('home', 'macos', 'stable')).not.toThrow();
  });

  test('a prerendered page counts only once the visitor opens it', () => {
    const page = Object.assign(new EventTarget(), { prerendering: true });
    let views = 0;
    whenActivated(page, () => views++);
    expect(views).toBe(0);
    page.dispatchEvent(new Event('prerenderingchange'));
    page.dispatchEvent(new Event('prerenderingchange'));
    expect(views).toBe(1);

    whenActivated(new EventTarget(), () => views++);
    expect(views).toBe(2);
  });

  test('counts on the live site only, unless a build names an endpoint', () => {
    expect(endpointFor('usetroupe.dev')).toBe('https://t.usetroupe.dev/batch');
    expect(endpointFor('www.usetroupe.dev')).toBe('https://t.usetroupe.dev/batch');
    expect(endpointFor('telemetry-t10.termul-landing.pages.dev')).toBeNull();
    expect(endpointFor('localhost')).toBeNull();
    expect(endpointFor('localhost', 'http://127.0.0.1:8799/batch')).toBe('http://127.0.0.1:8799/batch');
  });

  test('keeps only campaign values that cannot hold an email, a dotted hostname or a path', () => {
    expect(campaignFromSearch('?utm_source=YouTube&utm_campaign=launch_2026-12')).toEqual({
      utm_source: 'youtube',
      utm_campaign: 'launch_2026-12',
    });
    expect(campaignFromSearch('?utm_source=me@example.com&utm_campaign=news.ycombinator.com')).toEqual({});
    expect(campaignFromSearch('?utm_source=/home/me&utm_campaign=' + 'a'.repeat(41))).toEqual({});
    expect(campaignFromSearch('')).toEqual({});
  });

  test('names each route with a page from the catalog', () => {
    const cases: [string, string][] = [
      ['/', 'home'],
      ['/features/', 'features'],
      ['/pricing', 'pricing'],
      ['/faq/', 'faq'],
      ['/compare/', 'compare'],
      ['/privacy/', 'privacy'],
      ['/terms/', 'terms'],
      ['/testimonial/submit/', 'testimonials'],
      ['/testimonial/list', 'testimonials'],
      ['/no-such-page', 'other'],
      ['/constructor', 'other'],
    ];
    expect(cases.map(([path]) => [path, pageFromPath(path)])).toEqual(cases);
  });

  test('uses the page, OS and channel values of the Worker catalog', () => {
    expect([...LANDING_PAGES]).toEqual(catalog.landing_viewed.page);
    expect([...LANDING_PAGES]).toEqual(catalog.download_clicked.page);
    expect((['mac', 'windows', 'linux', 'other'] as const).map(downloadOs)).toEqual(['macos', 'windows', 'linux', 'macos']);
    for (const os of ['macos', 'windows', 'linux']) expect(catalog.download_clicked.os).toContain(os);
    expect(catalog.download_clicked.channel).toEqual(['stable', 'nightly']);
  });
});
