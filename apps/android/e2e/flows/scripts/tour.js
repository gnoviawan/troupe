// Asks the fixture for a part of the mockup's data (PATH_AND_QUERY, a /tour/seed or /tour/chat call)
// and waits until it is on the server. CONTROL comes from `maestro test -e` (run-suite.sh).
const ask = (path) => {
  const response = http.post(CONTROL + path, { body: '' })
  if (!response.ok)
    throw new Error('fixture ' + path + ' answered ' + response.status + ': ' + response.body)
  return json(response.body)
}
let state = ask(PATH_AND_QUERY)
for (let tries = 0; state.busy && tries < 90; tries++) {
  ask('/wait?ms=1000')
  state = ask('/tour/state')
}
if (state.busy) throw new Error('the tour data was not ready in time')
if (state.error) throw new Error('the tour data failed: ' + state.error)
