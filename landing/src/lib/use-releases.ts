import { useEffect, useState } from 'react';

import { DEFAULT_PLATFORM, correctedPaintedOs, detectPlatform, type Platform } from './platform';
import { fetchLiveReleases, RELEASES_SNAPSHOT, type ReleasesResponse } from './releases';

/**
 * Release data: the build-time snapshot first (matches the prerendered HTML),
 * then the live /api/releases data after hydration. A failed request keeps
 * the snapshot.
 */
export function useReleases(): ReleasesResponse {
  const [releases, setReleases] = useState<ReleasesResponse>(RELEASES_SNAPSHOT);

  useEffect(() => {
    const controller = new AbortController();
    void fetchLiveReleases(controller.signal).then((live) => {
      if (!live) return;
      setReleases((current) => ({
        stable: live.stable ?? current.stable,
        nightly: live.nightly ?? current.nightly,
        fetchedAt: live.fetchedAt,
      }));
    });
    return () => controller.abort();
  }, []);

  return releases;
}

/** The visitor's OS and chip. Starts as macOS so prerender and hydration match.
 *  File URLs update after detection. The visible CTA label does not: it comes
 *  from the head script and CSS. If high-entropy hints later disagree with
 *  that sync guess, we correct html[data-os] (rare; see correctedPaintedOs). */
export function usePlatform(): Platform {
  const [platform, setPlatform] = useState<Platform>(DEFAULT_PLATFORM);

  useEffect(() => {
    let active = true;
    void detectPlatform().then((detected) => {
      if (!active) return;
      setPlatform(detected);
      const next = correctedPaintedOs(detected.os, document.documentElement.dataset.os);
      if (next) document.documentElement.dataset.os = next;
    });
    return () => {
      active = false;
    };
  }, []);

  return platform;
}
