-- idle_rss_mb is the memory of the Troupe process when the weekly heartbeat leaves. Only Linux
-- reports it.
SELECT
  toStartOfWeek(timestamp, 1) AS week,
  quantileExact(0.5)(mb) AS p50_mb,
  quantileExact(0.95)(mb) AS p95_mb
FROM (
  SELECT timestamp, toInt(properties.idle_rss_mb) AS mb
  FROM events
  WHERE event = 'heartbeat' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
  LIMIT 1 BY uuid
)
WHERE mb IS NOT NULL
GROUP BY week
ORDER BY week
LIMIT 100
