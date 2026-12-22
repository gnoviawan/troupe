SELECT
  toStartOfWeek(timestamp, 1) AS week,
  quantileExact(0.5)(if(event = 'app_started', ms, NULL)) AS startup_p50_ms,
  quantileExact(0.95)(if(event = 'app_started', ms, NULL)) AS startup_p95_ms,
  quantileExact(0.5)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p50_ms,
  quantileExact(0.95)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p95_ms
FROM (
  SELECT timestamp, event, toInt(if(event = 'app_started', properties.startup_ms, properties.latency_ms)) AS ms
  FROM events
  WHERE event IN ('app_started', 'chat_opened') AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 12 WEEK
  LIMIT 1 BY uuid
)
WHERE ms IS NOT NULL
GROUP BY week
ORDER BY week
LIMIT 100
