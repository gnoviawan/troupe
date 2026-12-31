/**
 * Regenerates feature/chat/src/androidHostTest/resources/handoff/vectors.json from the PWA's own
 * handoff builder, so the Kotlin port is checked against the real TypeScript output.
 *
 *   bun apps/android/tools/handoff-vectors/gen.ts          # rewrite vectors.json
 *   bun apps/android/tools/handoff-vectors/gen.ts --check  # exit 1 when vectors.json is stale
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  buildHandoffSummary,
  sanitizeHandoffWireBlocks
} from '../../../../src/renderer/components/chat/handoff-summary'
import type { ContentBlock, ToolCall } from '../../../../src/renderer/lib/acp-api'
import { isPlanToolCall } from '../../../../src/renderer/lib/plan-session'
import type { ChatMessage } from '../../../../src/renderer/stores/acp-store'

const OUT = join(import.meta.dir, '../../feature/chat/src/androidHostTest/resources/handoff/vectors.json')

type Block = Record<string, unknown> & { type: string }

interface VMessage {
  role: 'user' | 'agent' | 'thought'
  blocks: Block[]
  seq: number | null
  timestamp: number
  streaming: boolean
  subagentUpdate: boolean
}

interface VTool {
  toolCallId: string
  title: string | null
  kind: string | null
  status: string | null
  rawInput: unknown
  locations: Array<{ path: string; line?: number }>
  content: Block[]
  meta: unknown
  seq: number | null
  timestamp: number | null
}

interface Case {
  name: string
  messages?: VMessage[]
  toolCalls?: VTool[]
  agentName: string | null
  pendingText: string
  maxTurns?: number
  /** Set for the structured-draft variant (`switch.ts`): the composer's wire blocks. */
  pendingWire?: Block[]
}

function msg(
  role: VMessage['role'],
  seq: number | null,
  text: string,
  extra: Partial<VMessage> = {}
): VMessage {
  return {
    role,
    blocks: [{ type: 'text', text }],
    seq,
    timestamp: (seq ?? 0) * 10,
    streaming: false,
    subagentUpdate: false,
    ...extra
  }
}

function tool(id: string, seq: number | null, partial: Partial<VTool> = {}): VTool {
  return {
    toolCallId: id,
    title: null,
    kind: null,
    status: null,
    rawInput: null,
    locations: [],
    content: [],
    meta: null,
    seq,
    timestamp: seq == null ? null : seq * 10,
    ...partial
  }
}

function transcript(turnCount: number): VMessage[] {
  const out: VMessage[] = []
  for (let i = 1; i <= turnCount; i++) {
    const base = (i - 1) * 2
    out.push(msg('user', base + 1, `user message ${i}`))
    out.push(msg('agent', base + 2, `agent reply ${i}`))
  }
  return out
}

const contextToken = (text: string, language?: string): string =>
  `\uE008${language === undefined ? '' : `${language}\u001F`}${encodeURIComponent(text)}\uE009`

const JS_WHITESPACE =
  '\t\u000B\u000C \u00A0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2008\u2009\u200A\u2028\u2029\u202F\u205F\u3000\uFEFF'

const cases: Case[] = [
  {
    name: 'happy-path',
    messages: [
      msg('user', 1, 'Fix the login bug in auth.ts'),
      msg('agent', 3, 'The bug is on line 12 — a stale session token.'),
      msg('user', 4, 'Also add a test for it'),
      msg('agent', 5, 'Done — test added.')
    ],
    toolCalls: [
      tool('t1', 2, { kind: 'read', rawInput: { path: 'src/auth.ts', startLine: 1, endLine: 40 } })
    ],
    agentName: 'OMP',
    pendingText: 'continue the refactor'
  },
  { name: 'empty-transcript-pending', agentName: 'OMP', pendingText: 'hi' },
  { name: 'pending-newlines-kept', agentName: 'OMP', pendingText: 'first line\n\nsecond line' },
  {
    name: 'empty-pending-summary-only',
    messages: [msg('user', 1, 'hello'), msg('agent', 2, 'hi there')],
    agentName: 'OMP',
    pendingText: ''
  },
  { name: 'both-empty', agentName: null, pendingText: '' },
  { name: 'both-empty-whitespace-draft', agentName: null, pendingText: ' \n\t\u3000' },
  {
    name: 'whitespace-only-draft-summary-only',
    messages: [msg('user', 1, 'hello')],
    agentName: 'OMP',
    pendingText: '  \n\t '
  },
  {
    name: 'tokens-well-formed',
    messages: [
      msg(
        'user',
        1,
        'Run \uE000deploy\uE001 for \uE004build\uE005 and \uE006auth.ts\u001F/src/auth.ts\uE007'
      ),
      msg('agent', 2, 'done \uE000deploy\uE001')
    ],
    agentName: 'OMP',
    pendingText: 'ship \uE000lint\uE001'
  },
  {
    name: 'tokens-display-keeps-raw-pending',
    messages: [msg('user', 1, 'go')],
    agentName: 'OMP',
    pendingText: 'ship \uE000lint\uE001'
  },
  {
    name: 'tokens-malformed-leftovers',
    messages: [msg('user', 1, 'broken \uE000stray and \uE006dangling')],
    agentName: 'OMP',
    pendingText: 'next \uE000open-ended'
  },
  {
    name: 'agent-name-with-sentinel',
    messages: [msg('user', 1, 'go')],
    agentName: 'OMP \uE000evil\uE001',
    pendingText: 'go'
  },
  {
    name: 'file-separator-malformed',
    messages: [msg('user', 1, 'broken \uE006auth\u001F/src/auth.ts')],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'fragment-truncation',
    messages: [msg('user', 1, 'a'.repeat(4000))],
    toolCalls: [tool('t1', 2, { kind: 'execute', rawInput: { command: 'a'.repeat(4000) } })],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'attachment-only-user-turn',
    messages: [
      {
        role: 'user',
        blocks: [{ type: 'image', data: 'x', mimeType: 'image/png' }],
        seq: 1,
        timestamp: 10,
        streaming: false,
        subagentUpdate: false
      },
      msg('agent', 2, 'got the screenshot, thanks')
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'multiline-collapse',
    messages: [msg('agent', 2, 'line one\nline two\n\nline three')],
    toolCalls: [
      tool('t1', 1, { kind: 'execute', rawInput: { command: 'echo hi\necho bye\n\nsync' } })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'streaming-and-blank-tail',
    messages: [
      msg('user', 1, 'hi'),
      msg('agent', 2, 'hello'),
      msg('agent', 3, '', { streaming: true }),
      msg('agent', 4, '   ')
    ],
    agentName: 'OMP',
    pendingText: 'again'
  },
  {
    name: 'think-tool-excluded',
    messages: [msg('user', 1, 'why did it fail?'), msg('agent', 3, 'type error')],
    toolCalls: [tool('t1', 2, { kind: 'think', rawInput: { thought: 'internal reasoning here' } })],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'streaming-agent-excluded',
    messages: [
      msg('user', 1, 'hi'),
      msg('agent', 2, 'settled reply'),
      msg('agent', 3, 'still streaming, not settled', { streaming: true })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'empty-agent-prelude-dropped',
    messages: [msg('agent', 1, ''), msg('user', 2, 'start')],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'body-budget-100-tools',
    messages: [msg('user', 1, 'run everything')],
    toolCalls: Array.from({ length: 100 }, (_, i) =>
      tool(`t${i}`, i + 2, {
        kind: 'execute',
        rawInput: { command: `step ${i} ${'x'.repeat(180)}` }
      })
    ),
    agentName: 'OMP',
    pendingText: 'go'
  },
  { name: 'cap-60-turns', messages: transcript(60), agentName: 'OMP', pendingText: 'go' },
  {
    name: 'cap-13-turns-no-phantom-omission',
    messages: transcript(13),
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'cap-14-turns-singular-omission',
    messages: transcript(14),
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'max-turns-2',
    messages: transcript(5),
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: 2
  },
  {
    name: 'max-turns-1',
    messages: transcript(4),
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: 1
  },
  {
    name: 'max-turns-0-uses-default',
    messages: transcript(14),
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: 0
  },
  {
    name: 'max-turns-negative-uses-default',
    messages: transcript(14),
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: -3
  },
  {
    name: 'agent-name-null',
    messages: [msg('user', 1, 'hello'), msg('agent', 2, 'hi')],
    agentName: null,
    pendingText: 'go'
  },
  {
    name: 'agent-name-empty',
    messages: [msg('user', 1, 'hello'), msg('agent', 2, 'hi')],
    agentName: '',
    pendingText: 'go'
  },
  {
    name: 'agent-name-blank',
    messages: [msg('user', 1, 'hello'), msg('agent', 2, 'hi')],
    agentName: '   ',
    pendingText: 'go'
  },
  {
    name: 'agent-name-newline',
    messages: [msg('user', 1, 'hello')],
    agentName: ' Claude\nCode\u3000',
    pendingText: 'go'
  },
  {
    name: 'agent-name-only-sentinels',
    messages: [msg('user', 1, 'hello')],
    agentName: '\uE000\uE001\u2007',
    pendingText: 'go'
  },
  {
    name: 'thought-message-excluded',
    messages: [
      msg('user', 1, 'why did it fail?'),
      msg('thought', 2, 'internal reasoning about the stack trace'),
      msg('agent', 3, 'The build failed on a type error.')
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'ordering-tool-between-by-seq',
    messages: [msg('user', 1, 'inspect the file'), msg('agent', 3, 'looks fine')],
    toolCalls: [tool('t1', 2, { kind: 'read', rawInput: { path: 'src/a.ts' } })],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'ordering-seqless-by-timestamp',
    messages: [
      msg('agent', null, 'second', { timestamp: 20 }),
      msg('user', null, 'first', { timestamp: 10 })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'ordering-seqless-before-seq-and-ties',
    messages: [
      msg('user', 5, 'live question'),
      msg('user', null, 'old history', { timestamp: 900 }),
      msg('agent', 6, 'tie message first', { timestamp: 70 }),
      msg('agent', 6, 'tie earlier timestamp', { timestamp: 50 })
    ],
    toolCalls: [
      tool('t-tie', 6, { kind: 'execute', rawInput: { command: 'tie tool' }, timestamp: 70 }),
      tool('t-old', null, {
        kind: 'execute',
        rawInput: { command: 'seqless tool' },
        timestamp: 100
      }),
      tool('t-nots', null, { kind: 'execute', rawInput: { command: 'no timestamp tool' } })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'determinism-input',
    messages: [...transcript(15), msg('user', 99, 'final \uE000skill\uE001 note')],
    toolCalls: [
      tool('t1', 50, { kind: 'edit', content: [{ type: 'diff', path: 'x.ts', newText: 'a\nb' }] })
    ],
    agentName: 'OMP',
    pendingText: 'wrap up'
  },
  {
    name: 'unicode-whitespace-collapse',
    messages: [
      msg('user', 1, `a${JS_WHITESPACE}b${[...JS_WHITESPACE].join('c')}d`),
      msg('agent', 2, `${JS_WHITESPACE}kept\u0085nel\u180Emvs\u001Cfs\u200Bzw${JS_WHITESPACE}`)
    ],
    toolCalls: [tool('t1', 3, { kind: 'execute', rawInput: { command: 'ls\u00A0-la\u3000src' } })],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'unicode-whitespace-trim-draft',
    messages: [msg('user', 1, 'hello')],
    agentName: 'OMP',
    pendingText: `${JS_WHITESPACE}\n\r  keep\u00A0inner\u2028lines ${JS_WHITESPACE}\n`
  },
  {
    name: 'non-js-whitespace-not-trimmed',
    messages: [msg('user', 1, '\u001Cuser\u0085')],
    agentName: '\u001DOMP\u001E',
    pendingText: '\u001Cdraft\u0085\u180E'
  },
  {
    name: 'figure-space-edges',
    messages: [msg('user', 1, 'hi')],
    agentName: 'OMP',
    pendingText: '\u2007\u2007padded\u2007draft\u2007'
  },
  {
    name: 'sentinel-sweep',
    messages: [
      msg('user', 1, 'u\uE000\uE001\uE002\uE003\uE004\uE005\uE006\uE007\u001F\u2007x'),
      msg('agent', 2, 'a\uE008\uE009\uE00A\uE00B\uE00C\uE00D\uE00E\uE00F\uE010\uE011y')
    ],
    agentName: 'OMP',
    pendingText: 'p\uE003\uE007\u001F\uE005\u2007q'
  },
  {
    name: 'skill-padding-and-commands',
    messages: [
      msg(
        'user',
        1,
        '\uE000review\uE001\uE002\u2007\u2007\uE003 then \uE004a\uE005 \uE004\uE005 \uE004b\uE005 \uE000x\uE001\uE002open'
      ),
      msg('agent', 2, '\uE000\uE001empty skill and \uE005 stray end')
    ],
    agentName: 'OMP',
    pendingText: '\uE004plan\uE005 \uE000skill\uE001\uE002\u2007\uE003 go'
  },
  {
    name: 'other-pill-tokens',
    messages: [
      msg(
        'user',
        1,
        [
          'conv \uE00ARelease notes\u001Fsess-1\uE00B',
          'bad conv \uE00A\u001Fsess\uE00B',
          'tool \uE00Cbrowser\uE00D and \uE00Corchestrate\uE00D',
          'unknown \uE00Cnope\uE00D',
          'nested \uE00Cbro\uE00Ccanvas\uE00D',
          'canvas \uE00ELayer A\u001F12,34\uE00F',
          'bad canvas \uE00EL\u001F012\uE00F',
          'dup canvas \uE00EL\u001F5,5\uE00F',
          'note \uE010My note\u001Fn_1\uE011',
          'bad note \uE010N\u001Fbad id\uE011',
          'folder \uE006src/x/\u001F/abs/src/x/\uE007'
        ].join(' | ')
      )
    ],
    agentName: 'OMP',
    pendingText: 'see \uE00ARelease notes\u001Fsess-1\uE00B and \uE00Ccanvas\uE00D'
  },
  {
    name: 'selection-contexts',
    messages: [
      msg(
        'user',
        1,
        `compare ${contextToken('quoted line\n\nthird')} with ${contextToken('const a = ```x```', 'ts')}`
      ),
      msg('agent', 2, `echo ${contextToken('ünïcode 😀 text')} \\[Context 1] stays`)
    ],
    agentName: 'OMP',
    pendingText: `\uE004review\uE005 look at ${contextToken('line one\nline two')} and ${contextToken('', 'py')} [Context 1] here`
  },
  {
    name: 'selection-context-malformed',
    messages: [
      msg(
        'user',
        1,
        `bad uri \uE008%E0%A4%A\uE009 overlong \uE008%C0%80\uE009 surrogate \uE008%ED%A0%80\uE009 lone \uE008open`
      ),
      msg('agent', 2, 'typed [Context 2] with Context 1 (selected from the conversation): label')
    ],
    agentName: 'OMP',
    pendingText:
      'typed [Context 1] and \\[Context 3] beside (selected from the conversation): \uE000s\uE001'
  },
  {
    name: 'plan-tool-and-fences',
    messages: [
      msg('user', 1, 'make a plan'),
      msg('agent', 3, 'intro\n```termul-plan\n{"entries":[]}\n```\nafter the plan'),
      msg('user', 5, 'user text keeps\n```termul-plan\nx\n```\nits fence')
    ],
    toolCalls: [
      tool('plan1', 2, { kind: 'other', title: 'TodoWrite', rawInput: { todos: [] } }),
      tool('plan2', 4, {
        kind: 'execute',
        title: 'run',
        meta: { claudeCode: { toolName: 'mcp__troupe__plan' } }
      }),
      tool('t3', 6, { kind: 'search', rawInput: { query: 'needle' } })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'subagent-update-reads-as-agent',
    messages: [
      msg('user', 1, 'start the helpers'),
      msg('user', 2, 'helper finished the scan', { subagentUpdate: true }),
      msg('agent', 3, 'all done')
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'max-turns-anchor-after-prelude',
    messages: [
      msg('agent', 1, 'welcome prelude'),
      ...transcript(8).map((m) => ({
        ...m,
        seq: (m.seq ?? 0) + 10,
        timestamp: ((m.seq ?? 0) + 10) * 10
      }))
    ],
    toolCalls: [
      tool('t1', 12, { kind: 'read', rawInput: { path: '/r/one.ts', offset: 10, limit: 20 } }),
      tool('t2', 25, { kind: 'fetch', rawInput: { url: 'https://example.com/doc' } })
    ],
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: 3
  },
  {
    name: 'body-budget-with-anchor',
    messages: Array.from({ length: 12 }, (_, i) => [
      msg('user', i * 3 + 1, `question ${i} ${'q'.repeat(190)}`),
      msg('agent', i * 3 + 2, `answer ${i} ${'r'.repeat(190)}`)
    ]).flat(),
    toolCalls: Array.from({ length: 12 }, (_, i) =>
      tool(`t${i}`, i * 3 + 3, {
        kind: 'execute',
        rawInput: { command: `cmd ${i} ${'c'.repeat(190)}` }
      })
    ),
    agentName: 'OMP',
    pendingText: 'go',
    maxTurns: 10
  },
  {
    name: 'surrogate-split-at-limit',
    messages: [
      msg('user', 1, `${'a'.repeat(199)}😀${'b'.repeat(20)}`),
      msg('agent', 2, `${'z'.repeat(200)}😀`)
    ],
    agentName: 'OMP',
    pendingText: 'emoji 😀 draft'
  },
  {
    name: 'tool-kinds',
    messages: [msg('user', 1, 'do things')],
    toolCalls: [
      tool('t1', 2, { kind: 'search', rawInput: { pattern: 'TODO' } }),
      tool('t2', 3, { kind: 'fetch', title: 'Fetch docs' }),
      tool('t3', 4, {
        kind: 'edit',
        locations: [{ path: '/repo/src/main.kt', line: 3 }],
        content: [
          { type: 'diff', path: '/repo/src/main.kt', oldText: 'x\ny\n', newText: 'x\nz\nw\n' }
        ]
      }),
      tool('t4', 5, { kind: 'execute', status: 'in_progress', rawInput: { cmd: 'make build' } }),
      tool('t5', 6, { kind: 'switch_mode', title: 'Plan mode' }),
      tool('t6', 7, {
        kind: 'read',
        status: 'pending',
        rawInput: { file_path: 'C:\\w\\notes.md' }
      }),
      tool('t7', 8, { kind: 'delete', title: 'remove it' }),
      tool('t8', 9, { kind: 'execute', status: 'completed', title: '  spaced title  ' }),
      tool('t9', 10, { kind: 'search', rawInput: { query: 'multi\nline\u00A0query' } })
    ],
    agentName: 'OMP',
    pendingText: 'go'
  },
  {
    name: 'blocks-variant',
    messages: [msg('user', 1, 'hello'), msg('agent', 2, 'hi')],
    agentName: 'OMP',
    pendingText: 'ship \uE000lint\uE001',
    pendingWire: [
      { type: 'text', text: 'ship (lint) \uE000lint\uE001\n\nwith \u2007pad\u001F' },
      { type: 'image', data: 'aGk=', mimeType: 'image/png' },
      { type: 'text', text: 'note', annotations: { priority: 1 } },
      { type: 'resource_link', uri: 'file:///a/b.ts', name: 'b.ts' }
    ]
  },
  {
    name: 'blocks-variant-no-summary',
    agentName: 'OMP',
    pendingText: 'x',
    pendingWire: [
      { type: 'text', text: '  keeps \uE004cmd\uE005 edges  ' },
      { type: 'image', data: 'aGk=', mimeType: 'image/jpeg' }
    ]
  }
]

function toChatMessage(m: VMessage, i: number): ChatMessage {
  return {
    id: `m${i}`,
    role: m.role,
    blocks: m.blocks as unknown as ContentBlock[],
    streaming: m.streaming,
    timestamp: m.timestamp,
    ...(m.seq != null ? { seq: m.seq } : {}),
    ...(m.subagentUpdate ? { subagentUpdate: {} as ChatMessage['subagentUpdate'] } : {})
  } as ChatMessage
}

function toToolCall(t: VTool): ToolCall {
  const out: Record<string, unknown> = { toolCallId: t.toolCallId }
  if (t.title != null) out.title = t.title
  if (t.kind != null) out.kind = t.kind
  if (t.status != null) out.status = t.status
  if (t.rawInput != null) out.rawInput = t.rawInput
  if (t.locations.length > 0) out.locations = t.locations
  if (t.content.length > 0) out.content = t.content
  if (t.meta != null) out._meta = t.meta
  if (t.seq != null) out.seq = t.seq
  if (t.timestamp != null) out.timestamp = t.timestamp
  return out as unknown as ToolCall
}

function vector(c: Case) {
  const messages = c.messages ?? []
  const tools = c.toolCalls ?? []
  const toolCalls = tools.map(toToolCall)
  const result = buildHandoffSummary({
    messages: messages.map(toChatMessage),
    toolCalls,
    agentName: c.agentName,
    pendingText: c.pendingText,
    ...(c.maxTurns !== undefined ? { options: { maxTurns: c.maxTurns } } : {})
  })
  const expected: Record<string, unknown> = {
    summaryText: result.summaryText,
    wireBlocks: result.wireBlocks,
    displayBlocks: result.displayBlocks
  }
  if (c.pendingWire) {
    // The structured-draft dispatch in stores/acp-store/slices/switch.ts.
    const swept = sanitizeHandoffWireBlocks(c.pendingWire as unknown as ContentBlock[])
    expected.blocksWire =
      result.summaryText.length > 0 ? [{ type: 'text', text: result.summaryText }, ...swept] : swept
  }
  return {
    name: c.name,
    input: {
      messages,
      toolCalls: tools.map((t, i) => ({ ...t, planTool: isPlanToolCall(toolCalls[i]) })),
      agentName: c.agentName,
      pendingText: c.pendingText,
      maxTurns: c.maxTurns ?? null,
      pendingWire: c.pendingWire ?? null
    },
    expected
  }
}

const names = new Set<string>()
for (const c of cases) {
  if (names.has(c.name)) throw new Error(`duplicate vector name ${c.name}`)
  names.add(c.name)
}

// Every non-ASCII or control unit is \u-escaped so invisible sentinels stay reviewable in diffs.
const json = `${JSON.stringify({ vectors: cases.map(vector) }, null, 2).replace(
  /[^\x20-\x7E\n]/g,
  (ch) => `\\u${ch.charCodeAt(0).toString(16).padStart(4, '0')}`
)}\n`

if (process.argv.includes('--check')) {
  let current = ''
  try {
    current = readFileSync(OUT, 'utf8')
  } catch {}
  if (current !== json) {
    console.error(`${OUT} is stale; rerun bun apps/android/tools/handoff-vectors/gen.ts`)
    process.exit(1)
  }
  console.log(`${cases.length} vectors up to date`)
} else {
  writeFileSync(OUT, json)
  console.log(`wrote ${cases.length} vectors to ${OUT}`)
}
