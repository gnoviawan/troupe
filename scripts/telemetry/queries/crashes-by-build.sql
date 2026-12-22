-- $exception has no version. The build ID in $debug_images names one build of one platform, and only
-- crashes of the Troupe process on Linux and macOS have it.
SELECT
  if(empty(build_id), 'no build ID', build_id) AS build,
  uniqExact(install) AS installs,
  uniqExact(crash) AS crashes,
  min(day) AS first_seen,
  max(day) AS last_seen
FROM (
  SELECT
    distinct_id AS install,
    uuid AS crash,
    toDate(timestamp) AS day,
    JSONExtractString(ifNull(toString(properties.$debug_images), ''), 1, 'debug_id') AS build_id
  FROM events
  WHERE event = '$exception' AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
    AND JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'type') = 'panic'
)
GROUP BY build
ORDER BY last_seen DESC, installs DESC, build
LIMIT 50
