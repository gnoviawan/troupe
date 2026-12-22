-- Distinct installs per day, never raw events. A crash is a panic. An app error is a script error
-- in a React client. Events without a client come from the Troupe process itself.
SELECT
  toDate(timestamp) AS day,
  concat(
    ifNull(toString(properties.client), 'host'),
    if(JSONExtractString(ifNull(toString(properties.$exception_list), ''), 1, 'type') = 'panic', ' crash', ' error')
  ) AS kind,
  uniqExact(distinct_id) AS installs
FROM events
WHERE event = '$exception' AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
GROUP BY day, kind
ORDER BY day, kind
LIMIT 1000
