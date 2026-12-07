import { describe, expect, test } from 'bun:test';

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  OS_BOOTSTRAP_SCRIPT,
  archFromHint,
  archFromRenderer,
  correctedPaintedOs,
  detectPlatform,
  osFromUserAgent,
  osLabel,
  otherDesktopOs,
  pickDownload,
} from '../src/lib/platform';
import type { ReleaseChannel } from '../src/lib/releases';

const MAC_UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15';
const WIN_UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36';
const LINUX_UA = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36';
const IPHONE_UA = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';

const channel: ReleaseChannel = {
  version: '0.4.60',
  tag: 'v0.4.60',
  publishedAt: '2026-11-07T05:44:20Z',
  releaseUrl: 'https://github.com/gnoviawan/troupe/releases/tag/v0.4.60',
  assets: {
    macArm: 'https://x/arm.dmg',
    macIntel: 'https://x/x64.dmg',
    windows: 'https://x/setup.exe',
    linuxAppImage: 'https://x/app.AppImage',
  },
};

describe('osFromUserAgent', () => {
  test('desktop systems', () => {
    expect(osFromUserAgent(MAC_UA)).toBe('mac');
    expect(osFromUserAgent(WIN_UA)).toBe('windows');
    expect(osFromUserAgent(LINUX_UA)).toBe('linux');
  });

  test('phones and iPads are "other"', () => {
    expect(osFromUserAgent(IPHONE_UA)).toBe('other');
    expect(osFromUserAgent(MAC_UA, 5)).toBe('other');
  });
});

describe('chip', () => {
  test('client hints', () => {
    expect(archFromHint('arm')).toBe('arm');
    expect(archFromHint('x86')).toBe('x64');
    expect(archFromHint(undefined)).toBe('unknown');
  });

  test('WebGL renderer', () => {
    expect(archFromRenderer('Apple M2 Pro')).toBe('arm');
    expect(archFromRenderer('Apple GPU')).toBe('arm');
    expect(archFromRenderer('Intel(R) Iris(TM) Plus Graphics')).toBe('x64');
    expect(archFromRenderer(null)).toBe('unknown');
  });
});

describe('detectPlatform', () => {
  test('uses high-entropy hints when present', async () => {
    const result = await detectPlatform({
      userAgent: MAC_UA,
      userAgentData: {
        platform: 'macOS',
        getHighEntropyValues: async () => ({ platform: 'macOS', architecture: 'arm' }),
      },
    });
    expect(result).toEqual({ os: 'mac', arch: 'arm' });
  });

  test('falls back to the WebGL renderer on Safari', async () => {
    const result = await detectPlatform({ userAgent: MAC_UA, maxTouchPoints: 0 }, () => 'Apple M3');
    expect(result).toEqual({ os: 'mac', arch: 'arm' });
  });

  test('unknown Mac chip stays unknown', async () => {
    const result = await detectPlatform({ userAgent: MAC_UA }, () => null);
    expect(result).toEqual({ os: 'mac', arch: 'unknown' });
  });
});

describe('pickDownload', () => {
  test('Mac with unknown chip gets Apple silicon', () => {
    expect(pickDownload(channel, { os: 'mac', arch: 'unknown' })).toEqual({ url: 'https://x/arm.dmg', fileLabel: 'Apple silicon' });
  });

  test('Intel Mac', () => {
    expect(pickDownload(channel, { os: 'mac', arch: 'x64' }).url).toBe('https://x/x64.dmg');
  });

  test('Windows and Linux', () => {
    expect(pickDownload(channel, { os: 'windows', arch: 'x64' }).url).toBe('https://x/setup.exe');
    expect(pickDownload(channel, { os: 'linux', arch: 'x64' }).url).toBe('https://x/app.AppImage');
  });

  test('missing file falls back to the release page', () => {
    const noFiles = { ...channel, assets: {} };
    expect(pickDownload(noFiles, { os: 'windows', arch: 'x64' })).toEqual({
      url: channel.releaseUrl,
      fileLabel: 'Release page',
    });
  });
});

describe('OS bootstrap script', () => {
  test('stays in sync with the inline script in index.html', () => {
    const html = readFileSync(resolve(import.meta.dir, '../index.html'), 'utf8');
    const match = html.match(/<script>\(function\(d\)\{var n=navigator[\s\S]*?\}\)\(document\);<\/script>/);
    expect(match?.[0]).toBe(`<script>${OS_BOOTSTRAP_SCRIPT}</script>`);
  });

  test('paints the same OS as osFromUserAgent', () => {
    const cases: Array<{ ua: string; touch?: number }> = [
      { ua: MAC_UA },
      { ua: WIN_UA },
      { ua: LINUX_UA },
      { ua: IPHONE_UA },
      { ua: MAC_UA, touch: 5 },
      { ua: 'UnknownBot/1.0' },
    ];
    for (const item of cases) {
      let painted = '';
      const document = {
        documentElement: {
          setAttribute(_name: string, value: string) {
            painted = value;
          },
        },
      };
      const navigator = { userAgent: item.ua, maxTouchPoints: item.touch ?? 0 };
      const run = new Function('document', 'navigator', OS_BOOTSTRAP_SCRIPT);
      run(document, navigator);
      expect(painted).toBe(osFromUserAgent(item.ua, item.touch ?? 0));
    }
  });
});

describe('otherDesktopOs', () => {
  test('omits the current OS, and treats "other" as macOS', () => {
    expect(otherDesktopOs('mac')).toEqual(['windows', 'linux']);
    expect(otherDesktopOs('windows')).toEqual(['mac', 'linux']);
    expect(otherDesktopOs('linux')).toEqual(['mac', 'windows']);
    expect(otherDesktopOs('other')).toEqual(['windows', 'linux']);
  });

  test('formats the approved subline copy', () => {
    const alsoFor = (os: 'mac' | 'windows' | 'linux' | 'other') => {
      const [a, b] = otherDesktopOs(os);
      return `Also for ${osLabel(a)} and ${osLabel(b)}`;
    };
    expect(alsoFor('windows')).toBe('Also for macOS and Linux');
    expect(alsoFor('mac')).toBe('Also for Windows and Linux');
    expect(alsoFor('linux')).toBe('Also for macOS and Windows');
    expect(alsoFor('other')).toBe('Also for Windows and Linux');
  });
});

describe('correctedPaintedOs', () => {
  test('corrects a wrong desktop guess', () => {
    expect(correctedPaintedOs('windows', 'mac')).toBe('windows');
    expect(correctedPaintedOs('mac', 'windows')).toBe('mac');
    expect(correctedPaintedOs('linux', undefined)).toBe('linux');
  });

  test('leaves a correct or phone paint alone', () => {
    expect(correctedPaintedOs('windows', 'windows')).toBeNull();
    expect(correctedPaintedOs('mac', undefined)).toBeNull();
    expect(correctedPaintedOs('mac', 'other')).toBeNull();
    expect(correctedPaintedOs('other', 'mac')).toBeNull();
  });
});
