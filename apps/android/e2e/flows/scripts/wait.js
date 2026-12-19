// Waits SECONDS seconds on the fixture's clock (Maestro has no sleep command).
// runScript env: SECONDS.
let left = Number(SECONDS) * 1000
while (left > 0) {
  const step = Math.min(left, 5000)
  const response = http.post(CONTROL + '/wait?ms=' + step, { body: '' })
  if (!response.ok) throw new Error('fixture /wait answered ' + response.status)
  left -= step
}
