-- Grouped by the text of the message, so one bug with a changing number in its message is several
-- rows. PostHog's Error tracking page groups by stack trace instead.
SELECT
  ifNull(toString(properties.client), 'host') AS client,
  JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'type') AS type,
  substring(JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'value'), 1, 160) AS message,
  uniqExact(distinct_id) AS installs,
  count(DISTINCT uuid) AS reports,
  max(toDate(timestamp)) AS last_seen
FROM events
WHERE event = '$exception' AND timestamp >= toStartOfDay(now()) - INTERVAL 27 DAY
GROUP BY client, type, message
ORDER BY installs DESC, reports DESC, message
LIMIT 25
