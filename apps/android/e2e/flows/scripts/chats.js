// Reads or changes the host's chat list through the fixture (server-fixture.ts `GET /chats`,
// `POST /chats/rename`, `POST /chats/archive`). runScript env:
//   ACTION   find: store the chat whose title contains MATCH in output.chat
//            rename: rename output.chat on the host to TITLE
//            archive, unarchive: archive output.chat on the host, or bring it back
//            expect-place: wait up to 10 s until the host holds output.chat as PLACE says it:
//              pinned, archived, or none (neither)
//            expect-title: fail unless the host lists output.chat as TITLE
//            expect-gone: fail while the host still lists output.chat
//   MATCH, TITLE as above.
function chats() {
  const response = http.get(CONTROL + '/chats')
  if (!response.ok) throw new Error('fixture /chats answered ' + response.status)
  return json(response.body).chats
}

function stored() {
  if (!output.chat) throw new Error('no chat found yet: run ACTION=find first')
  return chats().filter((chat) => chat.sessionId === output.chat.sessionId)[0]
}

if (ACTION === 'find') {
  const found = chats().filter((chat) => (chat.title || '').indexOf(MATCH) >= 0)[0]
  if (!found) throw new Error('the host lists no chat titled like "' + MATCH + '"')
  output.chat = found
} else if (ACTION === 'rename') {
  const path =
    '/chats/rename?sessionId=' +
    encodeURIComponent(output.chat.sessionId) +
    '&title=' +
    encodeURIComponent(TITLE)
  const response = http.post(CONTROL + path, { body: '' })
  if (!response.ok)
    throw new Error('fixture ' + path + ' answered ' + response.status + ': ' + response.body)
} else if (ACTION === 'archive' || ACTION === 'unarchive') {
  const path =
    '/chats/archive?sessionId=' +
    encodeURIComponent(output.chat.sessionId) +
    '&archived=' +
    (ACTION === 'archive' ? '1' : '0')
  const response = http.post(CONTROL + path, { body: '' })
  if (!response.ok)
    throw new Error('fixture ' + path + ' answered ' + response.status + ': ' + response.body)
} else if (ACTION === 'expect-place') {
  // The phone shows a change before the host has it.
  const until = Date.now() + 10000
  let held = ''
  while (true) {
    const response = http.get(CONTROL + '/chats/places')
    if (!response.ok) throw new Error('fixture /chats/places answered ' + response.status)
    const place = json(response.body).places[output.chat.sessionId] || {}
    held = place.archivedAt ? 'archived' : place.pinKey ? 'pinned' : 'none'
    if (held === PLACE || Date.now() > until) break
    http.post(CONTROL + '/wait?ms=300', { body: '' })
  }
  if (held !== PLACE) throw new Error('the host holds the chat as ' + held + ', not ' + PLACE)
} else if (ACTION === 'expect-title') {
  const chat = stored()
  if (!chat) throw new Error('the host no longer lists ' + output.chat.sessionId)
  if (chat.title !== TITLE)
    throw new Error('the host lists "' + chat.title + '", not "' + TITLE + '"')
} else if (ACTION === 'expect-gone') {
  if (stored()) throw new Error('the host still lists ' + output.chat.sessionId)
} else {
  throw new Error('unknown ACTION ' + ACTION)
}
