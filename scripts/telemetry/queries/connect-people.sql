-- Connect sends these three events keyed by the owner hash, so the distinct IDs are people.
SELECT
  toStartOfWeek(timestamp, 1) AS week,
  uniqExactIf(distinct_id, event = 'connect_signed_up') AS signed_up,
  uniqExactIf(distinct_id, event = 'connect_host_linked') AS linked_a_computer,
  uniqExactIf(distinct_id, event = 'connect_relay_session_started') AS used_the_relay
FROM events
WHERE event IN ('connect_signed_up', 'connect_host_linked', 'connect_relay_session_started')
  AND timestamp >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
GROUP BY week
ORDER BY week
LIMIT 100
