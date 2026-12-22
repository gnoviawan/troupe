-- One heartbeat per install per week. Weeks without a chat are left out, so idle servers do not pull
-- the median down.
SELECT
  toStartOfWeek(timestamp, 1) AS week,
  quantileExact(0.5)(chats) AS median_chats,
  quantileExact(0.9)(chats) AS p90_chats
FROM (
  SELECT timestamp, toInt(properties.chats_7d) AS chats
  FROM events
  WHERE event = 'heartbeat' AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
  LIMIT 1 BY uuid
)
WHERE chats > 0
GROUP BY week
ORDER BY week
LIMIT 100
