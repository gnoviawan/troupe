-- Every ping has a new random ID, so this counts pings and never installs or users.
SELECT
  toDate(timestamp) AS day,
  concat(ifNull(toString(properties.os), 'unknown'), ' ', ifNull(toString(properties.surface), 'unknown')) AS platform,
  count(DISTINCT uuid) AS pings
FROM events
WHERE event = 'daily_ping' AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
GROUP BY day, platform
ORDER BY day, platform
LIMIT 1000
