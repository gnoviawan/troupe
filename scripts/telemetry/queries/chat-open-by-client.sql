SELECT
  client,
  uniqExact(install) AS installs,
  count() AS opens,
  quantileExact(0.5)(ms) AS p50_ms,
  quantileExact(0.95)(ms) AS p95_ms
FROM (
  SELECT
    distinct_id AS install,
    ifNull(toString(properties.client), 'unknown') AS client,
    toInt(properties.latency_ms) AS ms
  FROM events
  WHERE event = 'chat_opened' AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY
  LIMIT 1 BY uuid
)
GROUP BY client
ORDER BY opens DESC, client
LIMIT 10
