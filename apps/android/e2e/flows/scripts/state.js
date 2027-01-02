// Reads the fixture's state (host id and name, seeded projects and chat) into output.state.
const response = http.get(CONTROL + '/state')
if (!response.ok) throw new Error('fixture /state answered ' + response.status)
output.state = json(response.body)
