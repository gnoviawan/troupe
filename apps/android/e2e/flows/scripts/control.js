// Calls the server fixture's control API (apps/android/e2e/server-fixture.ts).
// runScript env: PATH_AND_QUERY (for example "/pair" or "/server/restart?downMs=10000"),
// OUTPUT (optional): the name the JSON answer is stored under in `output`.
// CONTROL and FLOW come from `maestro test -e` (run-suite.sh).
const response = http.post(CONTROL + PATH_AND_QUERY, { body: '' })
if (!response.ok) {
  throw new Error(
    'fixture ' + PATH_AND_QUERY + ' answered ' + response.status + ': ' + response.body
  )
}
if (typeof OUTPUT !== 'undefined' && OUTPUT) {
  output[OUTPUT] = json(response.body)
}
