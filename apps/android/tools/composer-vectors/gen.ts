/**
 * Regenerates feature/chat/src/androidHostTest/resources/composer/vectors.json from the PWA's own composer, so
 * the phone's prompts are checked against the real TypeScript output.
 *
 *   bun apps/android/tools/composer-vectors/gen.ts          # rewrite vectors.json
 *   bun apps/android/tools/composer-vectors/gen.ts --check  # exit 1 when vectors.json is stale
 *
 * Each send is a list of steps (type, pick, move the caret). The steps run here through the PWA's
 * token functions and the real `useChatComposer().buildPromptParts` and `buildComposerSend`; the
 * Kotlin test runs the same steps through the phone's draft.
 */
import './dom'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import type { PendingAttachment } from '../../../../src/renderer/components/chat/chat-attachments'
import { buildComposerSend } from '../../../../src/renderer/components/chat/composer-send-blocks'
import { previewQueuedPrompt } from '../../../../src/renderer/components/chat/prompt-queue-utils'
import { findSlashTrigger } from '../../../../src/renderer/components/chat/slash-menu-model'
import {
  type UseChatComposerArgs,
  useChatComposer
} from '../../../../src/renderer/components/chat/use-chat-composer'
import {
  type ComposerMentions,
  useComposerMentions
} from '../../../../src/renderer/components/chat/use-composer-mentions'
import type { ContentBlock } from '../../../../src/renderer/lib/acp-api'
import { SKILL_PAD_DEFAULT } from '../../../../src/renderer/lib/composer/doc-to-prompt'
import { retryWireBlocks } from '../../../../src/renderer/lib/composer/retry-wire'
import { serializeSelectionContexts } from '../../../../src/renderer/lib/composer/selection-context'
import { composerWireText } from '../../../../src/renderer/lib/composer/wire-text'
import { basename } from '../../../../src/renderer/lib/path-basename'
import {
  insertCommandToken,
  insertSkillToken,
  sanitizeDisplayText
} from '../../../../src/renderer/lib/skill-tokens'

const OUT = join(import.meta.dir, '../../feature/chat/src/androidHostTest/resources/composer/vectors.json')

type Step =
  | { do: 'type'; text: string }
  /** Moves the caret to just before the first `text` in the draft. */
  | { do: 'before'; text: string }
  | { do: 'command'; name: string }
  | { do: 'skill'; name: string }
  | { do: 'file'; path: string; absPath: string }

type VAttachment =
  | { kind: 'image'; name: string; mimeType: string; data: string }
  | { kind: 'text'; name: string; mimeType: string; text: string }

const SKILLS = [
  { name: 'bmad-build', path: '/home/me/.agents/skills/bmad-build/SKILL.md' },
  { name: 'ui-review', path: '/w/app/.claude/skills/ui review/SKILL.md' }
]

const type = (text: string): Step => ({ do: 'type', text })
const before = (text: string): Step => ({ do: 'before', text })
const command = (name: string): Step => ({ do: 'command', name })
const skill = (name: string): Step => ({ do: 'skill', name })
const file = (path: string): Step => ({ do: 'file', path, absPath: `/w/app/${path}` })

const IMAGE: VAttachment = { kind: 'image', name: 'shot.png', mimeType: 'image/png', data: 'aGk=' }
const NOTES: VAttachment = {
  kind: 'text',
  name: 'release notes.md',
  mimeType: 'text/markdown',
  text: '# Notes\nship it'
}

/** The brief's shapes. Each one also runs with an image and with an image plus a text file. */
const SENDS: Array<{ name: string; steps: Step[] }> = [
  { name: 'plain text', steps: [type('  fix the test  ')] },
  { name: 'typed command stays text', steps: [type('/review the diff')] },
  { name: 'typed mention stays text', steps: [type('look at @src/login.ts')] },
  { name: 'command alone', steps: [type('/re'), command('review')] },
  { name: 'command and args', steps: [type('/'), command('compact'), type('keep the plan')] },
  {
    name: 'command mid-sentence',
    steps: [type('Please /re'), command('review'), type('the last change')]
  },
  {
    name: 'command before existing text',
    steps: [type('see now'), before('now'), type('/re'), command('review')]
  },
  {
    name: 'command with newlines',
    steps: [type('Two lines\n/'), command('review'), type('\nafter')]
  },
  {
    name: 'second command is refused',
    steps: [type('/re'), command('review'), type('and /co'), command('compact')]
  },
  { name: 'skill alone', steps: [type('/bm'), skill('bmad-build')] },
  { name: 'skill and args', steps: [type('/bm'), skill('bmad-build'), type('the login story')] },
  { name: 'skill mid-sentence', steps: [type('use /bm'), skill('bmad-build'), type('for this')] },
  {
    name: 'same skill twice',
    steps: [type('/bm'), skill('bmad-build'), type('then /bm'), skill('bmad-build')]
  },
  {
    name: 'two skills',
    steps: [type('/bm'), skill('bmad-build'), type('then /ui'), skill('ui-review')]
  },
  { name: 'file alone', steps: [type('@log'), file('src/login.ts')] },
  { name: 'file mid-sentence', steps: [type('look at @log'), file('src/login.ts'), type('again')] },
  {
    name: 'same file twice',
    steps: [type('@l'), file('src/login.ts'), type('and @l'), file('src/login.ts')]
  },
  { name: 'file name with odd characters', steps: [type('@l'), file('docs/häl lo#1.md')] },
  { name: 'folder alone', steps: [type('@ro'), file('src/routes/')] },
  { name: 'folder mid-sentence', steps: [type('tidy @ro'), file('src/routes/'), type('please')] },
  {
    name: 'folder and file',
    steps: [type('move @l'), file('src/login.ts'), type('to @ro'), file('src/routes/')]
  },
  {
    name: 'command and folder',
    steps: [type('/re'), command('review'), type('@ro'), file('src/routes/')]
  },
  {
    name: 'command and file',
    steps: [type('/re'), command('review'), type('@log'), file('src/login.ts')]
  },
  {
    name: 'command and skill',
    steps: [type('/re'), command('review'), type('with /bm'), skill('bmad-build')]
  },
  {
    name: 'command, skill, file and folder',
    steps: [
      type('/re'),
      command('review'),
      type('with /bm'),
      skill('bmad-build'),
      type('in @log'),
      file('src/login.ts'),
      type('and @ro'),
      file('src/routes/'),
      type('\nthanks')
    ]
  }
]

/** Display strings only another client can make. The phone shows, resends and queues them. */
const DISPLAYS: Array<{ name: string; display: string }> = [
  { name: 'context', display: 'Explain \uE008two%20lines%0A%0Aof%20text\uE009 now' },
  {
    name: 'code context after a command',
    display: '\uE004review\uE005 \uE008ts\u001Fconst%20x%20%3D%201\uE009 ok'
  },
  { name: 'two contexts', display: '\uE008a\uE009 and \uE008b\uE009 vs [Context 1]' },
  {
    name: 'typed context label',
    display: 'Context 1 (selected from the conversation): [Context 1]'
  },
  { name: 'tool', display: 'Try \uE00Cbrowser\uE00D here ' },
  { name: 'unknown tool', display: 'Try \uE00Cwarp\uE00D here' },
  { name: 'conversation', display: 'As in \uE00ALogin work\u001Fc-12\uE00B ' },
  { name: 'canvas', display: 'Match \uE00EHero (canvas: old)\u001F12,34\uE00F ' },
  {
    name: 'every sendable pill',
    display:
      '\uE004review\uE005 \uE000bmad-build\uE001\uE002\u2007\uE003 \uE006src/a.ts\u001F/w/app/src/a.ts\uE007 \uE008q\uE009 \uE00Ccomu\uE00D'
  }
]

const NOTE_DISPLAY = {
  name: 'note',
  display: 'Per \uE010Ship (note: Friday)\u001Fn_1\uE011 please'
}

function pending(a: VAttachment, index: number): PendingAttachment {
  return a.kind === 'image'
    ? {
        kind: 'image',
        id: `a${index}`,
        name: a.name,
        mimeType: a.mimeType,
        base64: a.data,
        previewUrl: ''
      }
    : {
        kind: 'file-embed',
        id: `a${index}`,
        name: a.name,
        mimeType: a.mimeType,
        text: a.text,
        size: a.text.length
      }
}

/** The `@` menu's own pick handler, given the row the menu builds for this path. */
function pickFile(
  value: string,
  caret: number,
  { path, absPath }: Extract<Step, { do: 'file' }>
): { value: string; caret: number } {
  let mentions: ComposerMentions | null = null
  function Probe(): null {
    mentions = useComposerMentions({
      rootPath: '/w/app',
      disabled: true,
      recents: [],
      onStageFileRef: () => {},
      projectId: null
    })
    return null
  }
  renderToStaticMarkup(createElement(Probe))
  const relPath = path.replace(/\/$/, '')
  const match = { relPath, absPath, name: basename(relPath), ignored: false }
  const next = (mentions as ComposerMentions | null)?.select(
    value,
    caret,
    path.endsWith('/')
      ? { kind: 'use-folder', match: { ...match, kind: 'dir' } }
      : { kind: 'file', match }
  )
  if (!next) throw new Error(`no @ word at ${caret} in ${JSON.stringify(value)}`)
  return next
}

/** The composer value after `steps`, through the token functions its pick handlers call. */
function compose(steps: Step[]): string {
  let value = ''
  let caret = 0
  for (const step of steps) {
    if (step.do === 'type') {
      value = value.slice(0, caret) + step.text + value.slice(caret)
      caret += step.text.length
      continue
    }
    if (step.do === 'before') {
      caret = value.indexOf(step.text)
      continue
    }
    if (step.do === 'file') {
      const next = pickFile(value, caret, step)
      value = next.value
      caret = next.caret
      continue
    }
    const trigger = findSlashTrigger(value, caret)
    if (!trigger) throw new Error(`no slash word at ${caret} in ${JSON.stringify(value)}`)
    const length = trigger.end - trigger.start
    if (step.do === 'skill') {
      const next = insertSkillToken(value, trigger.end, step.name, length, SKILL_PAD_DEFAULT)
      value = next.value
      caret = next.caret
    } else {
      const next = insertCommandToken(value, trigger.end, step.name, length)
      if (next.inserted) {
        value = next.value
        caret = next.caret
      }
    }
  }
  return value
}

/** What the PWA's send button hands to the store, from the hook both of its composers use. */
function send(
  value: string,
  attachments: PendingAttachment[]
): ReturnType<typeof buildComposerSend> {
  let result: ReturnType<typeof buildComposerSend> = null
  const args = {
    value,
    setValue: () => {},
    editorRef: { current: null },
    slashMenuRef: { current: null },
    commands: [],
    configOptions: [],
    modes: null,
    skills: SKILLS.map((s) => ({ ...s, description: '', scope: 'project' })),
    disabled: false,
    onSetConfig: () => {},
    onSetMode: () => {},
    mentions: { open: false, update: () => {} },
    projectId: null,
    scheduleRestoreCaret: () => {}
  } as unknown as UseChatComposerArgs
  function Probe(): null {
    result = buildComposerSend(useChatComposer(args).buildPromptParts(), attachments)
    return null
  }
  renderToStaticMarkup(createElement(Probe))
  return result
}

const textBlock = (text: string): ContentBlock => ({ type: 'text', text }) as ContentBlock
const skillsIn = (display: string) =>
  SKILLS.filter((s) => display.includes(`\uE000${s.name}\uE001`))
const readable = (display: string) => ({
  preview: previewQueuedPrompt([textBlock(display)]).text,
  copy: sanitizeDisplayText(serializeSelectionContexts(display))
})

const attachmentSets: Array<{ suffix: string; attachments: VAttachment[] }> = [
  { suffix: '', attachments: [] },
  { suffix: ' + image', attachments: [IMAGE] },
  { suffix: ' + image and text file', attachments: [IMAGE, NOTES] }
]

const sends = [
  ...SENDS.flatMap(({ name, steps }) =>
    attachmentSets.map(({ suffix, attachments }) => ({ name: name + suffix, steps, attachments }))
  ),
  { name: 'attachments alone', steps: [], attachments: [IMAGE, NOTES] },
  { name: 'nothing', steps: [type('   ')], attachments: [] }
].map(({ name, steps, attachments }) => {
  const display = compose(steps)
  return {
    name,
    steps,
    attachments,
    display,
    ...readable(display),
    send: send(display, attachments.map(pending))
  }
})

const displays = DISPLAYS.flatMap(({ name, display }) =>
  attachmentSets.slice(0, 2).map(({ suffix, attachments }) => ({
    name: name + suffix,
    attachments,
    display,
    ...readable(display),
    send: send(display, attachments.map(pending))
  }))
)

const wireTexts = [NOTE_DISPLAY, ...DISPLAYS].map(({ name, display }) => ({
  name,
  display,
  wire: composerWireText(display, skillsIn(display))
}))

const image = { type: 'image', mimeType: 'image/png', data: 'aGk=' } as ContentBlock
const link = {
  type: 'resource_link',
  uri: 'file:///w/app/src/login.ts',
  name: 'login.ts'
} as ContentBlock
const retries = await Promise.all(
  [
    ...SENDS.map(({ name, steps }) => ({ name, blocks: [textBlock(compose(steps))] })),
    {
      name: 'command with an image',
      blocks: [textBlock(compose([type('/'), command('review')])), image]
    },
    {
      name: 'file already linked',
      blocks: [textBlock(compose([type('@l'), file('src/login.ts')])), link]
    },
    { name: 'image alone', blocks: [image] }
  ].map(async ({ name, blocks }) => {
    const text = blocks.map((b) => (b.type === 'text' ? String(b.text) : '')).join('')
    return { name, display: blocks, wire: await retryWireBlocks(blocks, skillsIn(text)) }
  })
)

/** Private-use characters are invisible in a diff, so the file carries them escaped. */
const json = `${JSON.stringify(
  { skills: SKILLS, sends, displays, wireTexts, retries },
  null,
  2
).replace(/[\u007F-\uFFFF]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`)}\n`

if (process.argv.includes('--check')) {
  if (readFileSync(OUT, 'utf8') !== json) {
    console.error('composer vectors are stale: run bun apps/android/tools/composer-vectors/gen.ts')
    process.exit(1)
  }
  console.log(
    `composer vectors are current (${sends.length + displays.length} sends, ${retries.length} retries)`
  )
} else {
  writeFileSync(OUT, json)
  console.log(`wrote ${sends.length + displays.length} sends and ${retries.length} retries`)
}
process.exit(0)
