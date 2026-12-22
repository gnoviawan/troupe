-- Week 1 is the 7 days that start on the day the install was first seen, week 2 the next 7 days.
-- A cell stays empty until every install of the row has lived through that week.
-- install_first_seen can repeat, so each install counts once, on its first day.
SELECT
  toStartOfWeek(first_day, 1) AS cohort_week,
  count() AS installs,
  if(toDate(now()) >= cohort_week + 20, round(100 * countIf(has(active_weeks, 2)) / installs, 1), NULL) AS week_2_pct,
  if(toDate(now()) >= cohort_week + 27, round(100 * countIf(has(active_weeks, 3)) / installs, 1), NULL) AS week_3_pct,
  if(toDate(now()) >= cohort_week + 34, round(100 * countIf(has(active_weeks, 4)) / installs, 1), NULL) AS week_4_pct,
  if(toDate(now()) >= cohort_week + 41, round(100 * countIf(has(active_weeks, 5)) / installs, 1), NULL) AS week_5_pct,
  if(toDate(now()) >= cohort_week + 48, round(100 * countIf(has(active_weeks, 6)) / installs, 1), NULL) AS week_6_pct,
  if(toDate(now()) >= cohort_week + 55, round(100 * countIf(has(active_weeks, 7)) / installs, 1), NULL) AS week_7_pct,
  if(toDate(now()) >= cohort_week + 62, round(100 * countIf(has(active_weeks, 8)) / installs, 1), NULL) AS week_8_pct
FROM (
  SELECT
    first_day,
    arrayMap(day -> intDiv(dateDiff('day', first_day, day), 7) + 1, active_days) AS active_weeks
  FROM (
    SELECT
      distinct_id AS install,
      minIf(toDate(timestamp), event = 'install_first_seen') AS first_day,
      groupUniqArrayIf(toDate(timestamp), event = 'active_day') AS active_days
    FROM events
    WHERE event IN ('install_first_seen', 'active_day')
    GROUP BY install
    HAVING countIf(event = 'install_first_seen') > 0
  )
)
WHERE first_day >= toStartOfWeek(now(), 1) - INTERVAL 25 WEEK
GROUP BY cohort_week
ORDER BY cohort_week
LIMIT 100
