SELECT
  version,
  uniqExact(install) AS installs,
  countIf(event = 'app_started') AS starts,
  quantileExact(0.5)(if(event = 'app_started', ms, NULL)) AS startup_p50_ms,
  quantileExact(0.95)(if(event = 'app_started', ms, NULL)) AS startup_p95_ms,
  countIf(event = 'chat_opened') AS chat_opens,
  quantileExact(0.5)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p50_ms,
  quantileExact(0.95)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p95_ms
FROM (
  SELECT
    distinct_id AS install,
    event,
    {{version}} AS version,
    toInt(if(event = 'app_started', properties.startup_ms, properties.latency_ms)) AS ms
  FROM events
  WHERE event IN ('app_started', 'chat_opened') AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
  LIMIT 1 BY uuid
)
WHERE ms IS NOT NULL
GROUP BY version
ORDER BY {{version_order}} DESC, version
LIMIT 500
