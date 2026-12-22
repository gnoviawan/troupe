-- GitHub's own counters, stored by scripts/telemetry/github-downloads.ts. A counter only grows, so
-- the highest stored value is the newest one.
SELECT release, platform, sum(downloads) AS downloads
FROM (
  SELECT
    toString(properties.release) AS release,
    toString(properties.platform) AS platform,
    max(toInt(properties.downloads)) AS downloads,
    max(toString(properties.published_at)) AS published_at
  FROM events
  WHERE event = 'github_release_downloads'
  GROUP BY release, platform
)
GROUP BY release, platform, published_at
ORDER BY published_at, platform
LIMIT 500
