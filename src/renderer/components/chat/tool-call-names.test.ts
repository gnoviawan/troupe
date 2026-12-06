import { describe, expect, it } from 'vitest'
import type { ToolCall } from '@/lib/acp-api'
import { humanToolTitle, toolCallName } from './tool-call-names'

function call(partial: Partial<ToolCall>): ToolCall {
  return { toolCallId: 't1', kind: 'other', status: 'completed', ...partial }
}

describe('toolCallName', () => {
  it('reads every agent form of an MCP tool name', () => {
    expect(toolCallName(call({ title: 'mcp__troupe__ask_user' }))).toEqual({
      server: 'troupe',
      tool: 'ask_user',
      loose: false
    })
    expect(toolCallName(call({ title: 'troupe: ask_user' }))).toEqual({
      server: 'troupe',
      tool: 'ask_user',
      loose: true
    })
    expect(toolCallName(call({ title: 'ask_user (troupe MCP Server)' }))).toEqual({
      server: 'troupe',
      tool: 'ask_user',
      loose: false
    })
    expect(toolCallName(call({ title: 'troupe.ask_user' }))?.tool).toBe('ask_user')
    expect(toolCallName(call({ title: 'ToolSearch' }))).toEqual({
      server: null,
      tool: 'ToolSearch',
      loose: false
    })
    expect(toolCallName(call({ title: 'Run the tests' }))).toBeNull()
  })

  it("prefers Claude's _meta tool name over the title", () => {
    const named = call({
      title: 'mcp__github__create_issue',
      _meta: { claudeCode: { toolName: 'mcp__troupe__read_chat' } }
    })
    expect(toolCallName(named)?.tool).toBe('read_chat')
  })
})

describe('humanToolTitle', () => {
  it('names Troupe tools in words, present tense while running', () => {
    const start = call({
      title: 'mcp__troupe__subagent_start',
      rawInput: { agent: 'codex', task: 't', title: 'Review PR' }
    })
    expect(humanToolTitle(start, false)).toEqual({
      verb: 'Started sub-agent',
      primary: 'Review PR',
      detail: null,
      icon: 'agent'
    })
    expect(humanToolTitle(start, true)?.verb).toBe('Starting sub-agent')
  })

  it('makes the phrase the subject when the input names nothing', () => {
    expect(humanToolTitle(call({ title: 'troupe: subagent_list_agents' }), false)).toEqual({
      verb: '',
      primary: 'Listed sub-agents',
      detail: null,
      icon: 'agent'
    })
  })

  it("shows another server's tool as words with the server as meta", () => {
    expect(humanToolTitle(call({ title: 'mcp__github__create_issue' }), false)).toEqual({
      verb: '',
      primary: 'Create issue',
      detail: 'github',
      icon: 'mcp'
    })
  })

  it('leaves prose with a colon and unknown titles alone', () => {
    expect(humanToolTitle(call({ title: 'Note: done' }), false)).toBeNull()
    expect(humanToolTitle(call({ title: 'Do a thing' }), false)).toBeNull()
    expect(humanToolTitle(call({ title: 'mcp__srv__do thing' }), false)).toBeNull()
  })

  it('lists the tools a ToolSearch select loads', () => {
    const search = call({ title: 'ToolSearch', rawInput: { query: 'select:Read,Edit' } })
    expect(humanToolTitle(search, false)).toMatchObject({
      verb: 'Loaded tools',
      primary: 'Read, Edit',
      icon: 'search'
    })
  })
})
