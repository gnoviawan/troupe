-- People are distinct owner hashes. An install without a Connect link has none, so people is a floor.
-- An install that was linked to two accounts counts for the last one.
SELECT
  week,
  count() AS active_installs,
  countIf(notEmpty(owner)) AS linked_installs,
  uniqExactIf(owner, notEmpty(owner)) AS linked_people
FROM (
  SELECT owner, arrayJoin(weeks) AS week
  FROM (
    SELECT
      distinct_id AS install,
      ifNull(argMaxIf(toString(properties.owner_hash), timestamp, event = 'install_owner_observed'), '') AS owner,
      groupUniqArrayIf(toStartOfWeek(timestamp, 1), event = 'active_day') AS weeks
    FROM events
    WHERE event IN ('install_owner_observed', 'active_day')
    GROUP BY install
  )
)
WHERE week >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
GROUP BY week
ORDER BY week
LIMIT 100
