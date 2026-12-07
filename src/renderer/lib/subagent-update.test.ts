import { describe, expect, it } from 'vitest'
import { parseSubagentUpdate, SUBAGENT_UPDATE_META_KEY } from './subagent-update'

const base = {
  runId: 'run-1',
  title: 'Patch builder',
  agentName: 'Codex',
  agentId: 'agent-child-1',
  configId: 'codex-config'
}

function block(value: unknown): Array<Record<string, unknown>> {
  return [
    {
      type: 'text',
      text: '[Troupe] Sub-agent update.',
      _meta: { [SUBAGENT_UPDATE_META_KEY]: value }
    }
  ]
}

describe('parseSubagentUpdate', () => {
  it('parses a valid settled, message and question batch', () => {
    const parsed = parseSubagentUpdate(
      block({
        version: 1,
        items: [
          {
            kind: 'settled',
            ...base,
            state: 'completed',
            excerpt: 'done',
            branch: 'sub-patch',
            diffStat: '2 files changed'
          },
          { kind: 'message', ...base, runId: 'run-2', text: 'halfway done' },
          {
            kind: 'question',
            ...base,
            runId: 'run-3',
            questionId: 'q-1',
            question: 'Ship it?',
            options: ['Yes', 'No']
          }
        ]
      })
    )

    expect(parsed).toEqual({
      version: 1,
      items: [
        {
          kind: 'settled',
          ...base,
          state: 'completed',
          excerpt: 'done',
          branch: 'sub-patch',
          diffStat: '2 files changed'
        },
        { kind: 'message', ...base, runId: 'run-2', text: 'halfway done' },
        {
          kind: 'question',
          ...base,
          runId: 'run-3',
          questionId: 'q-1',
          question: 'Ship it?',
          options: ['Yes', 'No']
        }
      ]
    })
  })

  it('returns null for malformed metadata', () => {
    expect(
      parseSubagentUpdate(block({ version: 1, items: [{ kind: 'message', ...base }] }))
    ).toBeNull()
    expect(parseSubagentUpdate(block({ version: 2, items: [] }))).toBeNull()
    expect(parseSubagentUpdate([{ type: 'text', text: 'plain' }])).toBeNull()
  })

  it('drops unknown item kinds and keeps known items', () => {
    const parsed = parseSubagentUpdate(
      block({
        version: 1,
        items: [
          { kind: 'future-kind', ...base, future: true },
          { kind: 'message', ...base, text: 'still useful' }
        ]
      })
    )

    expect(parsed).toEqual({
      version: 1,
      items: [{ kind: 'message', ...base, text: 'still useful' }]
    })
  })

  it('returns null when every item is unknown', () => {
    expect(
      parseSubagentUpdate(block({ version: 1, items: [{ kind: 'future-kind', ...base }] }))
    ).toBeNull()
  })
})
