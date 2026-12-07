/**
 * Tool call row vectors: what `describeToolCall` and `toolIconName` make of a
 * call, whether its JSON results print indented, and what `prettyJsonResult`
 * prints, and what Troupe's `ask_user` and `subagent_start` returned
 * (`askUserAnswer`, `subagentStartRunId`). `apps/rune/crates/ui/src/chat/tool_names_tests.rs` replays them.
 */

import {
  prettyJsonResult,
  prettyPrintsJson,
  toolIconName
} from '../../../src/renderer/components/chat/tool-call-format'
import {
  askUserAnswer,
  askUserAnswerLine,
  subagentStartRunId
} from '../../../src/renderer/components/chat/tool-call-results'
import { describeToolCall } from '../../../src/renderer/components/chat/tool-call-summary'
import type { ToolCall } from '../../../src/renderer/lib/acp-api'

export const toolCallSources = [
  'src/renderer/components/chat/tool-call-format.ts',
  'src/renderer/components/chat/tool-call-names.ts',
  'src/renderer/components/chat/tool-call-results.ts',
  'src/renderer/components/chat/tool-call-summary.ts'
]

export interface ToolCallCase {
  name: string
  call: ToolCall
}

const done = (call: Omit<ToolCall, 'toolCallId'>): ToolCall => ({
  toolCallId: 't1',
  kind: 'other',
  status: 'completed',
  ...call
})

export const toolCallCases: ToolCallCase[] = [
  {
    name: 'claude ask_user',
    call: done({ title: 'mcp__troupe__ask_user', rawInput: { question: 'Which branch?' } })
  },
  {
    name: 'running ask_user',
    call: done({ title: 'troupe: ask_user', status: 'in_progress', rawInput: { question: 'Ok?' } })
  },
  { name: 'ask_user without a question', call: done({ title: 'mcp__troupe__ask_user' }) },
  {
    name: 'subagent_start with a title',
    call: done({
      title: 'troupe: subagent_start',
      rawInput: { agent: 'codex', task: 'Review the diff', title: 'Review PR' }
    })
  },
  {
    name: 'subagent_start without a title',
    call: done({ title: 'troupe: subagent_start', rawInput: { agent: 'codex', task: 'x' } })
  },
  { name: 'subagent_list_agents', call: done({ title: 'troupe: subagent_list_agents' }) },
  {
    name: 'running subagent_wait',
    call: done({ title: 'troupe.subagent_wait', status: 'pending' })
  },
  {
    name: 'subagent_task_create',
    call: done({
      title: 'mcp__troupe__subagent_task_create',
      rawInput: { tasks: [{ title: 'Build' }, { key: 'b' }, { title: ' Test ' }, 'junk'] }
    })
  },
  {
    name: 'start_chat',
    call: done({ title: 'mcp__termul__start_chat', rawInput: { prompt: 'p', title: 'Docs' } })
  },
  {
    name: 'browser',
    call: done({ title: 'mcp__troupe__browser', rawInput: { action: 'navigate' } })
  },
  { name: 'mcp_install', call: done({ title: 'mcp__troupe__mcp_install' }) },
  { name: 'unlisted troupe tool', call: done({ title: 'mcp__troupe__automation_list' }) },
  { name: 'unlisted troupe tool, colon form', call: done({ title: 'Troupe: comu_click' }) },
  {
    name: 'claude meta tool name',
    call: done({
      title: 'Read chat history',
      _meta: { claudeCode: { toolName: 'mcp__troupe__read_chat' } }
    })
  },
  { name: 'other server', call: done({ title: 'mcp__github__create_issue' }) },
  { name: 'other server, colon form', call: done({ title: 'github: create_issue' }) },
  {
    name: 'other server, kebab tool',
    call: done({ title: 'mcp__claude_ai_Notion__notion-search' })
  },
  { name: 'gemini mcp title', call: done({ title: 'search_repos (github MCP Server)' }) },
  { name: 'prose with a colon', call: done({ title: 'Note: done' }) },
  { name: 'one-word colon tool', call: done({ title: 'github: search' }) },
  {
    name: 'ToolSearch select',
    call: done({ title: 'ToolSearch', rawInput: { query: 'select:Read, Edit,' } })
  },
  {
    name: 'running ToolSearch',
    call: done({ title: 'ToolSearch', status: 'in_progress', rawInput: { query: 'slack send' } })
  },
  { name: 'Skill', call: done({ title: 'Skill', rawInput: { skill: 'pdf' } }) },
  { name: 'KillShell', call: done({ title: 'KillShell', kind: undefined }) },
  { name: 'plain title', call: done({ title: 'Do a thing' }) },
  { name: 'no title or kind', call: done({ kind: undefined }) },
  {
    name: 'a kind wins over the tool name',
    call: done({
      title: 'mcp__troupe__browser',
      kind: 'fetch',
      rawInput: { url: 'https://example.com' }
    })
  },
  {
    name: 'a command keeps its output',
    call: done({ title: 'Run', kind: 'execute', rawInput: { command: 'cat a.json' } })
  },
  {
    name: 'a read keeps its contents',
    call: done({ kind: 'read', rawInput: { path: 'src/a.json', startLine: 1, endLine: 9 } })
  },
  {
    name: 'mcp tool with odd characters',
    call: done({ title: 'mcp__srv__do thing' })
  },
  {
    name: 'switch_mode keeps its own description',
    call: done({ kind: 'switch_mode', title: 'mcp__modes__enter_plan' })
  },
  {
    name: 'switch_mode running',
    call: done({ kind: 'switch_mode', status: 'in_progress', title: 'mcp__modes__enter_plan' })
  },
  {
    name: 'colon name with a NEL separator is not a tool name',
    call: done({ title: 'github:\u0085create_issue' })
  },
  {
    name: 'colon name with a BOM separator',
    call: done({ title: 'github:\ufeffcreate_issue' })
  },
  {
    name: 'ask_user answered, claude raw output blocks',
    call: done({
      title: 'mcp__troupe__ask_user',
      rawInput: { question: 'Which branch?', options: [{ label: 'main' }, { label: 'dev' }] },
      rawOutput: [
        {
          type: 'text',
          text: '{"answers":["main"," dev "," "],"free_text":null,"cancelled":false}'
        }
      ]
    })
  },
  {
    name: 'ask_user answered, text content with free text',
    call: done({
      title: 'troupe: ask_user',
      rawInput: { question: 'Why?' },
      content: [
        {
          type: 'content',
          content: {
            type: 'text',
            text: '{"answers":[],"free_text":"  because\\nit is ","cancelled":false}'
          }
        }
      ]
    })
  },
  {
    name: 'ask_user dismissed, codex envelope',
    call: done({
      title: 'ask_user (troupe MCP Server)',
      rawInput: { question: 'Go?' },
      rawOutput: {
        Ok: {
          content: [{ type: 'text', text: '{"answers":[],"free_text":null,"cancelled":true}' }]
        }
      }
    })
  },
  {
    name: 'ask_user structured content',
    call: done({
      title: 'mcp__troupe__ask_user',
      rawInput: { question: 'Pick' },
      rawOutput: { structuredContent: { answers: ['a', 7, 'b'], free_text: 'c' } }
    })
  },
  {
    name: 'ask_user with no answer at all',
    call: done({
      title: 'mcp__troupe__ask_user',
      rawInput: { question: 'Pick' },
      rawOutput: '{"answers":[],"free_text":"   ","cancelled":false}'
    })
  },
  {
    name: 'ask_user still running',
    call: done({
      title: 'mcp__troupe__ask_user',
      status: 'in_progress',
      rawInput: { question: 'Pick' },
      rawOutput: '{"answers":["a"],"cancelled":false}'
    })
  },
  {
    name: 'ask_user failed',
    call: done({
      title: 'mcp__troupe__ask_user',
      status: 'failed',
      rawInput: { question: 'Pick' },
      rawOutput: 'question must not be empty'
    })
  },
  {
    name: 'ask_user result nested too deep',
    call: done({
      title: 'mcp__troupe__ask_user',
      rawInput: { question: 'Pick' },
      rawOutput: `{"answers":["a"],"z":${'['.repeat(40)}${']'.repeat(40)}}`
    })
  },
  {
    name: 'another server ask_user is not troupe',
    call: done({
      title: 'mcp__other__ask_user',
      rawOutput: '{"answers":["a"],"cancelled":false}'
    })
  },
  {
    name: 'subagent_start launched a run',
    call: done({
      title: 'mcp__troupe__subagent_start',
      rawInput: { agent: 'codex', task: 'x', title: 'Review PR' },
      rawOutput: [
        {
          type: 'text',
          text: '{"subagentId":" run-7 ","state":"running","title":"Review PR","workspace":"/w"}'
        }
      ]
    })
  },
  {
    name: 'subagent_start refused',
    call: done({
      title: 'mcp__troupe__subagent_start',
      status: 'failed',
      rawOutput: '{"error":"too many running subagents (max 4)"}'
    })
  },
  {
    name: 'subagent_send names a run but is not a launch',
    call: done({
      title: 'mcp__troupe__subagent_send',
      rawOutput: '{"subagentId":"run-7","state":"running","queued":true}'
    })
  }
]

export const jsonCases: string[] = [
  '{"a":1,"b":[1,2],"c":{}}',
  '[]',
  '  [ {"x": "a,b:{c}"} , "q\\"uote\\\\" ]  ',
  '{"n": 1.50, "e": "\\u00e9", "nested": {"arr": [ ]}}',
  '{\n\t"emoji": "😀",\r\n "k": [true, false, null]\n}',
  'not json',
  '{"a":',
  '42',
  '"str"',
  '',
  // Bounds (PRETTY_JSON_MAX_DEPTH = 32, PRETTY_JSON_MAX_ADDED = 256 KiB): past either the
  // text keeps its own layout.
  `${'['.repeat(31)}[1]${']'.repeat(31)}`,
  `${'['.repeat(32)}[1]${']'.repeat(32)}`,
  `{"s":"${'['.repeat(40)}","a":[{"b":[]}]}`,
  `${'['.repeat(16000)}${']'.repeat(16000)}`,
  `${'['.repeat(20)}${'1,'.repeat(3000)}1${']'.repeat(20)}`,
  `${'['.repeat(20)}${'1,'.repeat(7000)}1${']'.repeat(20)}`
]

export function recordToolCall({ name, call }: ToolCallCase): Record<string, unknown> {
  return {
    name,
    call,
    summary: describeToolCall(call),
    icon: toolIconName(call),
    prettyJson: prettyPrintsJson(call),
    answer: askUserAnswer(call),
    answerLine: askUserAnswerLine(askUserAnswer(call)),
    subagentRun: subagentStartRunId(call)
  }
}

export function recordJson(text: string): Record<string, unknown> {
  return { text, pretty: prettyJsonResult(text) }
}
