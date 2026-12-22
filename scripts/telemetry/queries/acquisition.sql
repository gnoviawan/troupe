-- Installs first seen in the last 90 days, by their answer to "How did you hear about Troupe?".
-- The answer can arrive twice, so each install counts once, with its last answer.
SELECT source, count() AS installs, round(100 * installs / sum(installs) OVER (), 1) AS pct
FROM (
  SELECT
    distinct_id AS install,
    ifNull(
      nullIf(argMaxIf(toString(properties.source), timestamp, event = 'acquisition_answered'), ''),
      'no answer'
    ) AS source
  FROM events
  WHERE event IN ('install_first_seen', 'acquisition_answered')
    AND timestamp >= toStartOfDay(now()) - INTERVAL 89 DAY
  GROUP BY install
)
GROUP BY source
ORDER BY installs DESC, source
LIMIT 20
