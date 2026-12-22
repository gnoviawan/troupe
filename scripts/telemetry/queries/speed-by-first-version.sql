-- app_started and chat_opened have no version. In its first 24 hours an install still runs the version
-- it was first seen with, so only those hours count here.
SELECT
  version,
  uniqExact(install) AS installs,
  quantileExact(0.5)(if(event = 'app_started', ms, NULL)) AS startup_p50_ms,
  quantileExact(0.95)(if(event = 'app_started', ms, NULL)) AS startup_p95_ms,
  quantileExact(0.5)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p50_ms,
  quantileExact(0.95)(if(event = 'chat_opened', ms, NULL)) AS chat_open_p95_ms
FROM (
  SELECT install, version, tupleElement(sample, 1) AS at, tupleElement(sample, 2) AS event, tupleElement(sample, 3) AS ms, first_seen
  FROM (
    SELECT
      distinct_id AS install,
      minIf(timestamp, event = 'install_first_seen') AS first_seen,
      argMinIf(toString(properties.first_version), timestamp, event = 'install_first_seen') AS version,
      arrayJoin(groupUniqArrayIf(
        (timestamp, event, ifNull(toInt(if(event = 'app_started', properties.startup_ms, properties.latency_ms)), 0)),
        event IN ('app_started', 'chat_opened')
      )) AS sample
    FROM events
    WHERE event IN ('install_first_seen', 'app_started', 'chat_opened')
    GROUP BY install
    HAVING countIf(event = 'install_first_seen') > 0
  )
)
WHERE at < first_seen + INTERVAL 24 HOUR
GROUP BY version
ORDER BY min(first_seen) DESC
LIMIT 30
