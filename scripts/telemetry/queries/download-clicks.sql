-- Clicks, not people: one visitor who clicks twice counts twice.
SELECT
  toStartOfWeek(timestamp, 1) AS week,
  concat(ifNull(toString(properties.os), 'unknown'), ' ', ifNull(toString(properties.channel), 'unknown')) AS build,
  count(DISTINCT uuid) AS clicks
FROM events
WHERE event = 'download_clicked' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
GROUP BY week, build
ORDER BY week, build
LIMIT 1000
