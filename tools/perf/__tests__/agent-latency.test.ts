import { describe, expect, it } from 'vitest'
import {
  type AgentLatencyRun,
  formatAgentLatency,
  parseAgentLatencyArgs,
  parseHostTimings
} from '../agent-latency.ts'

describe('agent-latency', () => {
  it('parses the host boundary logs written by the ACP manager', () => {
    const log = [
      'INFO [acp] agent perf-1 initialized in 412ms: protocol=V1 auth_methods=[]',
      'INFO [acp] perf-1 session/new mcp prepared in 3ms servers=1',
      'INFO [acp] perf-1 session/new ready in 120ms (agent 101ms, host 19ms) ephemeral=false',
      'INFO [acp] perf-1 session/new mcp prepared in 1ms servers=1',
      'INFO [acp] perf-1 session/new ready in 40ms (agent 30ms, host 10ms) ephemeral=false'
    ].join('\n')
    expect(parseHostTimings(log)).toEqual({
      initializeMs: 412,
      mcpPreparedMs: [3, 1],
      sessionReadyMs: [120, 40],
      sessionAgentMs: [101, 30]
    })
  })

  it('reports n/a when the host logs are missing', () => {
    expect(parseHostTimings('')).toEqual({
      initializeMs: null,
      mcpPreparedMs: [],
      sessionReadyMs: [],
      sessionAgentMs: []
    })
  })

  it('parses flags, including a real agent command', () => {
    const args = parseAgentLatencyArgs([
      '--runs',
      '3',
      '--agent-command',
      '/usr/bin/opencode',
      '--agent-args',
      'acp',
      '--rate',
      '50'
    ])
    expect(args.runs).toBe(3)
    expect(args.agentCommand).toBe('/usr/bin/opencode')
    expect(args.agentArgs).toEqual(['acp'])
    expect(args.rate).toBe(50)
    expect(() => parseAgentLatencyArgs(['--runs', '0'])).toThrow()
    expect(() => parseAgentLatencyArgs(['--bogus'])).toThrow()
  })

  it('formats medians per metric', () => {
    const run = (spawnMs: number): AgentLatencyRun => ({
      spawnMs,
      coldSessionMs: 100,
      warmSessionMs: 20,
      firstChunkMs: null,
      turnMs: 1000,
      messageChunks: 10,
      eventsReceived: 12,
      framesReceived: 5,
      bytesReceived: 2000,
      bytesPerChunk: 200,
      host: { initializeMs: 50, mcpPreparedMs: [2], sessionReadyMs: [90], sessionAgentMs: [80] },
      errors: []
    })
    const report = formatAgentLatency(
      [run(300), run(100), run(200)],
      parseAgentLatencyArgs(['--runs', '3'])
    )
    expect(report).toContain('| spawn_agent (spawn + initialize), ms | 200 | 100 | 300 |')
    expect(report).toContain('| send_prompt → first chunk, ms | n/a | | |')
    expect(report).toContain('- session/new agent: 80')
  })
})
