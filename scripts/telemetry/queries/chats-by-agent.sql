SELECT
  toStartOfWeek(timestamp, 1) AS week,
  ifNull(toString(properties.agent), 'unknown') AS agent,
  count(DISTINCT uuid) AS chats
FROM events
WHERE event = 'chat_started' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 12 WEEK
GROUP BY week, agent
ORDER BY week, agent
LIMIT 1000
