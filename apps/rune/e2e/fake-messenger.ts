/**
 * A stand-in for the messenger on a person's phone, for the journey `phone`:
 *
 *   FAKE_MESSENGER_PORT=8390 bun apps/rune/e2e/fake-messenger.ts <ready-file>
 *
 * It speaks the methods of the Telegram Bot API that the host uses, as
 * `src-tauri/src/crew/messenger/test_server.rs` does for the host's own tests: news is given again until
 * a higher number is asked for, a newer asker ends the older one, and what the real one refuses is
 * refused here (a text over 4,096 characters, a button without a web address, a change that changes
 * nothing). It keeps what stands in every talk, as a person sees it there.
 *
 * The drive is the person. It sends its presses and messages to `POST /stand-in` and reads the talks at
 * `GET /stand-in`. The key is made up, and only an address on this computer listens.
 */

import { writeFileSync } from 'node:fs'
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'

const KEY = '123456789:not-a-real-key-not-a-real-key-xxx'
const CONTACT = {
  id: 123456789,
  is_bot: true,
  first_name: 'Kopi crew',
  username: 'kopi_crew_bot'
}
const DINA = {
  id: 4001,
  is_bot: false,
  first_name: 'Dina',
  last_name: 'Kopi',
  username: 'dina_kopi'
}
const STRANGER = { id: 666, is_bot: false, first_name: 'Joko' }
const PEOPLE = { dina: DINA, stranger: STRANGER }
const MAX_TEXT = 4096
/** A press is answered within this time, or the real one takes no answer any more. */
const PRESS_LASTS_MS = 15_000

type Json = null | boolean | number | string | Json[] | { [key: string]: Json }
type Fields = { [key: string]: Json }
type Who = keyof typeof PEOPLE

interface Button {
  words: string
  /** What the host gets when it is pressed. */
  code?: string
  link?: string
}

/** A message as it stands in a talk. */
interface Shown {
  id: number
  from: string
  text: string
  /** What it said when it was sent, once it says something else. */
  first?: string
  buttons: Button[]
  silent: boolean
  answers?: number
  file?: string
  changes: number
  at: number
}

/** What the next call of a method gets instead of an answer. */
type Fault =
  | { how: 'refuse'; status: number; text: string }
  | { how: 'too_many'; wait: number }
  /** The line breaks, and nothing was done. */
  | { how: 'breaks_before' }
  /** The line breaks after it was done. */
  | { how: 'breaks_after' }
  /** No answer at all. */
  | { how: 'silent' }

interface Answer {
  status: number
  body: Fields
}

let updates: Fields[] = []
let nextUpdate = 735_000_100
let nextMessage = 1
let nextPress = 1
/** Counts who asks for news. The newest one is the only one. */
let asked = 0
let away = false
let service = ''
const talks = new Map<number, Shown[]>()
const faults = new Map<string, Fault[]>()
const calls: Array<{
  method: string
  talk: number | null
  status: number
  began: number
  at: number
}> = []
const notices: Array<{ press: string; words: string }> = []
const pressed = new Map<string, number>()
const about: Fields = {}
const left: number[] = []
let typing = 0

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))
const taken = (result: Json): Answer => ({ status: 200, body: { ok: true, result } })
const refused = (status: number, why: string, more: Fields = {}): Answer => ({
  status,
  body: { ok: false, error_code: status, description: why, ...more }
})
const fields = (value: Json | undefined): Fields =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value : {}
const list = (value: Json | undefined): Json[] => (Array.isArray(value) ? value : [])

function talkOf(id: number): Shown[] {
  const talk = talks.get(id) ?? []
  talks.set(id, talk)
  return talk
}

function comes(update: Fields): number {
  const id = nextUpdate++
  updates.push({ update_id: id, ...update })
  return id
}

/** The words of a block, as one reads them on the phone. */
function wordsOf(block: Json): string {
  if (typeof block === 'string') return block
  if (Array.isArray(block)) return block.map(wordsOf).join('')
  const { type, text, cells } = fields(block)
  if (type !== 'table') return wordsOf(text ?? '')
  const row = (cells: Json) => list(cells).map((cell) => wordsOf(fields(cell).text ?? ''))
  return list(cells)
    .map((cells) => row(cells).join(' | '))
    .join('\n')
}

/** The words of a message, or why it is refused. */
function textOf(sent: Fields): string | Answer {
  const rich = fields(sent.rich_message)
  const text = sent.rich_message
    ? list(rich.blocks).map(wordsOf).join('\n\n')
    : String(sent.text ?? '')
  if (!text.trim()) return refused(400, 'Bad Request: message text is empty')
  if (!sent.rich_message && text.length > MAX_TEXT)
    return refused(400, 'Bad Request: message is too long')
  return text
}

function buttonsOf(sent: Fields): Button[] | Answer {
  const rows = list(fields(sent.reply_markup).inline_keyboard)
  const buttons: Button[] = []
  for (const key of rows.flatMap(list).map(fields)) {
    const button: Button = { words: String(key.text ?? '') }
    if (typeof key.callback_data === 'string') button.code = key.callback_data
    if (typeof key.url === 'string') button.link = key.url
    const long = Buffer.byteLength(button.code ?? '')
    if (long > 64) return refused(400, 'Bad Request: BUTTON_DATA_INVALID')
    if (button.link && !button.link.startsWith('https://'))
      return refused(400, 'Bad Request: inline keyboard button URL is invalid')
    if (!button.words || (!long && !button.link))
      return refused(400, 'Bad Request: text buttons are unallowed in the inline keyboard')
    buttons.push(button)
  }
  return buttons
}

const isAnswer = (value: unknown): value is Answer =>
  value !== null && typeof value === 'object' && 'status' in value

function sends(sent: Fields, file?: { name: string; text: string }): Answer {
  const talk = Number(sent.chat_id)
  if (left.includes(talk)) return refused(403, 'Forbidden: bot is not a member of the group chat')
  const text = file ? file.text : textOf(sent)
  if (isAnswer(text)) return text
  const buttons = buttonsOf(sent)
  if (isAnswer(buttons)) return buttons
  const answers = Number(fields(sent.reply_parameters).message_id)
  const message: Shown = {
    id: nextMessage++,
    from: 'crew',
    text,
    buttons,
    silent: String(sent.disable_notification) === 'true',
    changes: 0,
    at: Date.now(),
    ...(answers ? { answers } : {}),
    ...(file ? { file: file.name } : {})
  }
  talkOf(talk).push(message)
  return taken({ message_id: message.id, date: Math.floor(message.at / 1000) })
}

function changes(sent: Fields): Answer {
  const message = talkOf(Number(sent.chat_id)).find((one) => one.id === Number(sent.message_id))
  if (!message) return refused(400, 'Bad Request: message to edit not found')
  if (message.from !== 'crew') return refused(400, "Bad Request: message can't be edited")
  const text = textOf(sent)
  if (isAnswer(text)) return text
  const buttons = buttonsOf(sent)
  if (isAnswer(buttons)) return buttons
  if (text === message.text && JSON.stringify(buttons) === JSON.stringify(message.buttons))
    return refused(400, 'Bad Request: message is not modified')
  message.first ??= message.text
  message.changes += 1
  message.text = text
  message.buttons = buttons
  return taken({ message_id: message.id })
}

/** Forgets what is confirmed and gives the rest, or waits for some. A number beyond all there are ends
 * them all, so a host that asks with an old one after the numbers began anew loses them. */
async function news(asks: Fields, isGone: () => boolean): Promise<Answer | null> {
  const mine = ++asked
  const until = Date.now() + Number(asks.timeout ?? 0) * 1000
  const isNext = (one: Fields) =>
    asks.offset === undefined || Number(one.update_id) >= Number(asks.offset)
  // Once: a host that was killed in the middle of its question confirms nothing that came after.
  updates = updates.filter(isNext)
  for (;;) {
    if (isGone()) return null
    if (asked !== mine)
      return refused(
        409,
        'Conflict: terminated by other getUpdates request; make sure that only one'
      )
    const next = updates.filter(isNext)
    if (next.length > 0 || Date.now() >= until)
      return taken(next.slice(0, Number(asks.limit ?? 100)))
    await sleep(50)
  }
}

/** The fields of a form, and the file in it. */
function form(body: Buffer, type: string): { sent: Fields; file: { name: string; text: string } } {
  const border = `--${type.split('boundary=')[1]}`
  const sent: Fields = {}
  let file = { name: '', text: '' }
  for (const part of body.toString('utf8').split(border).slice(1, -1)) {
    const at = part.indexOf('\r\n\r\n')
    const value = part.slice(at + 4, -2)
    const head = part.slice(0, at)
    const name = /name="([^"]*)"/.exec(head)?.[1] ?? ''
    const fileName = /filename="([^"]*)"/.exec(head)?.[1]
    if (fileName !== undefined) file = { name: fileName, text: value }
    else sent[name] = value.startsWith('{') ? (JSON.parse(value) as Json) : value
  }
  return { sent, file }
}

async function method(
  name: string,
  body: Buffer,
  type: string,
  isGone: () => boolean
): Promise<Answer | null> {
  if (name === 'sendDocument') {
    const { sent, file } = form(body, type)
    return sends(sent, file)
  }
  const sent = body.length > 0 ? fields(JSON.parse(body.toString('utf8')) as Json) : {}
  switch (name) {
    case 'getMe':
      return taken(CONTACT)
    case 'getWebhookInfo':
      return taken({ url: service, has_custom_certificate: false, pending_update_count: 0 })
    case 'getUpdates':
      return news(sent, isGone)
    case 'sendMessage':
    case 'sendRichMessage':
      return sends(sent)
    case 'editMessageText':
      return changes(sent)
    case 'answerCallbackQuery': {
      const press = String(sent.callback_query_id)
      const at = pressed.get(press)
      if (at === undefined || Date.now() - at > PRESS_LASTS_MS)
        return refused(400, 'Bad Request: query is too old and response timeout expired')
      notices.push({ press, words: String(sent.text ?? '') })
      return taken(true)
    }
    case 'sendChatAction':
      typing += 1
      return taken(true)
    case 'setMyDescription':
    case 'setMyCommands':
      Object.assign(about, sent)
      return taken(true)
    case 'leaveChat':
      left.push(Number(sent.chat_id))
      return taken(true)
    default:
      return refused(404, 'Not Found: method not found')
  }
}

/** Who a call is for, which a form says too. */
function talkIn(body: Buffer): number | null {
  const found = /"?chat_id"?(?::|\r\n\r\n)(-?\d+)/.exec(body.toString('utf8'))
  return found ? Number(found[1]) : null
}

async function serves(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const parts: Buffer[] = []
  for await (const part of request) parts.push(part as Buffer)
  const body = Buffer.concat(parts)
  const says = ({ status, body }: { status: number; body: unknown }) => {
    // One connection for each call, as nothing may hang on an old one.
    response.writeHead(status, { 'content-type': 'application/json', connection: 'close' })
    response.end(JSON.stringify(body))
  }
  const path = request.url ?? ''
  if (path === '/stand-in') {
    says(request.method === 'GET' ? { status: 200, body: all() } : does(body))
    return
  }
  if (away) {
    request.socket.destroy()
    return
  }
  const [, bot = '', name = ''] = path.split('/')
  const began = Date.now()
  const note = (status: number) =>
    calls.push({ method: name, talk: talkIn(body), status, began, at: Date.now() })
  if (bot !== `bot${KEY}`) {
    note(401)
    says(refused(401, 'Unauthorized'))
    return
  }
  const fault = faults.get(name)?.shift()
  if (fault?.how === 'refuse' || fault?.how === 'too_many') {
    const answer =
      fault.how === 'refuse'
        ? refused(fault.status, fault.text)
        : refused(429, `Too Many Requests: retry after ${fault.wait}`, {
            parameters: { retry_after: fault.wait }
          })
    note(answer.status)
    says(answer)
    return
  }
  if (fault?.how === 'silent') {
    note(0)
    return
  }
  if (fault?.how === 'breaks_before') {
    note(0)
    request.socket.destroy()
    return
  }
  let hasLeft = false
  response.on('close', () => {
    hasLeft = true
  })
  const isGone = () => away || hasLeft || request.socket.destroyed
  const type = String(request.headers['content-type'] ?? '')
  const answer = await method(name, body, type, isGone)
  if (!answer || fault?.how === 'breaks_after') {
    note(0)
    request.socket.destroy()
    return
  }
  note(answer.status)
  says(answer)
}

/** All that a person could see there, and what the host did. */
const all = () => ({
  talks: Object.fromEntries(talks),
  notices,
  about,
  left,
  typing,
  calls,
  waiting: updates.length,
  faults: Object.fromEntries([...faults].filter(([, waiting]) => waiting.length > 0))
})

interface Does {
  do: 'writes' | 'presses' | 'changes' | 'group' | 'fails' | 'numbers' | 'away' | 'service'
  who?: Who
  text?: string
  /** Fields of a message besides the usual ones. */
  more?: Fields
  /** The message that is answered. */
  answers?: number
  on?: number
  words?: string
  method?: string
  fault?: Fault
  from?: number
  is?: boolean
}

const now = () => Math.floor(Date.now() / 1000)

/** What the person does on the phone, or the drive with the line. */
function does(body: Buffer): { status: number; body: unknown } {
  const it = JSON.parse(body.toString('utf8')) as Does
  const person = PEOPLE[it.who ?? 'dina']
  const chat = { id: person.id, type: 'private' }
  switch (it.do) {
    case 'writes': {
      const id = nextMessage++
      const text = it.text ?? ''
      talkOf(person.id).push({
        id,
        from: person.first_name,
        text: text || JSON.stringify(it.more),
        buttons: [],
        silent: false,
        changes: 0,
        at: Date.now(),
        ...(it.answers ? { answers: it.answers } : {})
      })
      const message: Fields = { message_id: id, date: now(), chat, from: person, ...it.more }
      if (text) message.text = text
      if (it.answers) message.reply_to_message = { message_id: it.answers, date: 0, chat }
      return { status: 200, body: { update: comes({ message }), message: id } }
    }
    case 'changes': {
      const message = talkOf(person.id).find((one) => one.id === it.on)
      if (!message) return { status: 404, body: { error: 'no such message' } }
      message.text = it.text ?? ''
      const edited = { message_id: message.id, date: now(), edit_date: now(), chat, from: person }
      return {
        status: 200,
        body: { update: comes({ edited_message: { ...edited, text: message.text } }) }
      }
    }
    case 'presses': {
      const message = talkOf(person.id).find((one) => one.id === it.on)
      const code = message?.buttons.find((button) => button.words === it.words)?.code
      if (!code) return { status: 404, body: { error: `no button ${it.words} on ${it.on}` } }
      const press = `press-${nextPress++}`
      pressed.set(press, Date.now())
      const query = {
        id: press,
        from: person,
        message: { message_id: Number(it.on), date: now(), chat },
        chat_instance: '1',
        data: code
      }
      return { status: 200, body: { update: comes({ callback_query: query }), press } }
    }
    case 'group': {
      const group = { id: -1007001, type: 'supergroup', title: 'Neighbours' }
      const id = nextMessage++
      const message = {
        message_id: id,
        date: now(),
        chat: group,
        from: person,
        text: it.text ?? ''
      }
      return { status: 200, body: { update: comes({ message }), talk: group.id } }
    }
    case 'fails': {
      const name = it.method ?? ''
      if (!it.fault) return { status: 400, body: { error: 'no fault' } }
      faults.set(name, [...(faults.get(name) ?? []), it.fault])
      return { status: 200, body: {} }
    }
    case 'numbers':
      // They do so after a week. By then it has thrown away what nobody fetched.
      updates = []
      nextUpdate = it.from ?? nextUpdate
      return { status: 200, body: {} }
    case 'away':
      away = it.is === true
      return { status: 200, body: {} }
    case 'service':
      service = it.text ?? ''
      return { status: 200, body: {} }
    default:
      return { status: 400, body: { error: 'unknown' } }
  }
}

const [ready] = process.argv.slice(2)
const port = Number(process.env.FAKE_MESSENGER_PORT)
if (!ready || !port) {
  console.error('usage: FAKE_MESSENGER_PORT=<port> fake-messenger.ts <ready-file>')
  process.exit(2)
}
const server = createServer((request, response) => {
  serves(request, response).catch((error) => {
    // Never with the path: it holds the key.
    console.error(
      `[messenger] a call failed: ${error instanceof Error ? error.message : 'unknown'}`
    )
    request.socket.destroy()
  })
})
// A look for news waits for most of a minute.
server.requestTimeout = 0
server.timeout = 0
server.listen(port, '127.0.0.1', () => {
  writeFileSync(ready, String(port))
  console.log(`[messenger] listens on 127.0.0.1:${port}`)
})
