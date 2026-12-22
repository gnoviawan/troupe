-- Installs first seen 28 to 117 days ago, so each one had time to reach week 4 (days 22 to 28).
-- Each step is counted by itself, because first_turn can arrive before first_chat.
-- chat_started and active_day stand in for first_chat and first_turn: an install that is older than
-- telemetry never sends those two.
SELECT
  ['1. Installed', '2. Started a chat', '3. Sent a prompt', '4. Active in week 2', '5. Active in week 4'][step] AS stage,
  [installed, chatted, prompted, week_2, week_4][step] AS installs,
  if(installed > 0, round(100 * installs / installed, 1), 0) AS pct_of_installed
FROM (
  SELECT
    count() AS installed,
    countIf(chats > 0) AS chatted,
    countIf(prompts > 0) AS prompted,
    countIf(arrayExists(day -> intDiv(dateDiff('day', first_day, day), 7) = 1, active_days)) AS week_2,
    countIf(arrayExists(day -> intDiv(dateDiff('day', first_day, day), 7) = 3, active_days)) AS week_4,
    arrayJoin([1, 2, 3, 4, 5]) AS step
  FROM (
    SELECT
      distinct_id AS install,
      minIf(toDate(timestamp), event = 'install_first_seen') AS first_day,
      countIf(event IN ('first_chat', 'chat_started')) AS chats,
      countIf(event IN ('first_turn', 'active_day')) AS prompts,
      groupUniqArrayIf(toDate(timestamp), event = 'active_day') AS active_days
    FROM events
    WHERE event IN ('install_first_seen', 'first_chat', 'chat_started', 'first_turn', 'active_day')
    GROUP BY install
    HAVING countIf(event = 'install_first_seen') > 0
  )
  WHERE first_day <= toDate(now()) - 28 AND first_day > toDate(now()) - 118
)
ORDER BY step
LIMIT 5
