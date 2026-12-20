// Records a named timestamp for this flow in the fixture's marks.jsonl (the suite timers).
// runScript env: MARK.
const response = http.post(CONTROL + '/mark?flow=' + FLOW + '&name=' + MARK, { body: '' })
if (!response.ok) throw new Error('fixture /mark answered ' + response.status)
