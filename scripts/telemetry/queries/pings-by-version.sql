-- Every ping has a new random ID, so this counts pings and never installs or users.
-- Nightly builds are grouped by minor version, because each one is a new version.
SELECT
  toDate(timestamp) AS day,
  if(is_nightly, concat('nightly ', minor), version) AS release,
  count(DISTINCT uuid) AS pings
FROM (
  SELECT
    timestamp,
    uuid,
    properties.channel = 'nightly' AS is_nightly,
    ifNull(toString(properties.version), 'unknown') AS version,
    arrayStringConcat(arraySlice(splitByChar('.', version), 1, 2), '.') AS minor
  FROM events
  WHERE event = 'daily_ping' AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
)
GROUP BY day, release
ORDER BY day, release
LIMIT 5000
