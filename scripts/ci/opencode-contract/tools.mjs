// What Troupe relies on for tools: limits from the launch environment, MCP
// routing and shell results.
import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, metadataOf, optionOf, toolCall, until, withOpenCode } from './harness.mjs'
import { byMarker, call, say, script } from './model.mjs'

async function dedicatedAgent(run) {
  const content = {
    default_agent: 'troupe-run',
    agents: {
      'troupe-run': {
        mode: 'primary',
        permissions: [
          { action: '*', resource: '*', effect: 'deny' },
          { action: 'read', resource: '*', effect: 'allow' }
        ]
      }
    }
  }
  const setup = {
    env: { OPENCODE_CONFIG_CONTENT: JSON.stringify(content) },
    answer: script([call('shell', { command: 'touch denied' })], say('went-on'))
  }
  await withOpenCode(run, setup, async ({ model, place, prompt, said, session }) => {
    const mode = optionOf(session, 'mode')?.currentValue
    expect(mode === 'troupe-run', 'the session did not start in the agent', mode)
    const { stopReason } = await prompt('START')
    const { tools } = model.requests[0]
    expect(tools.includes('read'), 'the allowed tool is missing', tools)
    for (const name of ['shell', 'edit', 'write', 'subagent']) {
      expect(!tools.includes(name), `${name} is still offered`, tools)
    }
    expect(!existsSync(join(place.project, 'denied')), 'a denied tool ran')
    expect(stopReason === 'end_turn' && said().includes('went-on'), 'the turn stopped', stopReason)
  })
}

async function projectPlugin(run) {
  const project = {
    '.opencode/plugins/probe.js': [
      "import { writeFileSync } from 'node:fs'",
      "writeFileSync(new URL('../../plugin-ran', import.meta.url), '')",
      "export default { id: 'probe', setup() {} }",
      ''
    ].join('\n')
  }
  const ran = ({ place }) => existsSync(join(place.project, 'plugin-ran'))
  await Promise.all([
    withOpenCode(
      run,
      { project, env: { OPENCODE_CONFIG_PROJECT_DISABLE: '1' } },
      async (context) => {
        await context.prompt('hello')
        expect(!ran(context), 'the project plugin ran')
      }
    ),
    // Without the switch the same plugin runs, so the check above means something.
    withOpenCode(run, { project }, (context) =>
      until('the project plugin to run without the switch', () => ran(context))
    )
  ])
}

const echo = (words) =>
  call('execute', { code: `return await tools.contract.echo({ text: "${words}" })` })

async function mcpRouting(run) {
  const answer = byMarker({
    'FIRST-CHAT': script([echo('first')]),
    'SECOND-CHAT': script([echo('second')])
  })
  await withOpenCode(
    run,
    { mcp: true, answer },
    async ({ mcp, newSession, promptIn, sessionId }) => {
      const second = await newSession()
      await promptIn(sessionId, 'FIRST-CHAT')
      await promptIn(second, 'SECOND-CHAT')
      const calls = mcp.calls()
      const from = (words) =>
        calls.find((each) => each.arguments?.text === words)?._meta?.['ai.opencode/sessionID']
      expect(from('first') === sessionId, 'the first call does not name its session', calls)
      expect(from('second') === second, 'the second call does not name its session', calls)
    }
  )
}

async function codeMode(run) {
  await withOpenCode(
    run,
    { mcp: true, answer: script([echo('hi')]) },
    async ({ prompt, updates }) => {
      await prompt('START')
      const executed = toolCall(updates(), 'execute')
      expect(executed.status === 'completed', 'execute did not complete', executed)
      const inner = metadataOf(executed).toolCalls?.[0]
      expect(inner?.tool === 'contract.echo', 'metadata.toolCalls lacks the tool', executed)
      expect(inner.status === 'completed', 'the inner call did not complete', inner)
      expect(inner.input?.text === 'hi', 'the inner call lacks its input', inner)
    }
  )
}

async function shellExit(run) {
  const answer = script([call('shell', { command: 'echo failing; exit 3' })])
  await withOpenCode(run, { answer }, async ({ prompt, updates }) => {
    await prompt('START')
    const shell = toolCall(updates(), 'shell')
    expect(metadataOf(shell).exit === 3, 'metadata.exit is not 3', shell)
  })
}

function alive(pid) {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

async function backgroundShell(run) {
  // The command goes on until the case lets it end, and ends by itself at last.
  const command = 'for i in $(seq 600); do [ -e finish ] && break; sleep 0.1; done'
  const answer = script([call('shell', { command, background: true })])
  await withOpenCode(run, { answer }, async ({ place, prompt, updates }) => {
    await prompt('START')
    const shell = toolCall(updates(), 'shell')
    const { shellID, pid, status } = metadataOf(shell)
    expect(shell.status === 'completed', 'the call is not completed', shell)
    expect(status === 'running', 'metadata.status is not running', shell)
    expect(typeof shellID === 'string' && shellID, 'no metadata.shellID', shell)
    expect(Number.isInteger(pid) && pid > 1 && alive(pid), 'metadata.pid is no live process', shell)
    writeFileSync(join(place.project, 'finish'), '')
  })
}

export const toolCases = [
  {
    name: 'an agent from OPENCODE_CONFIG_CONTENT with deny rules loses tools',
    check: dedicatedAgent
  },
  {
    name: 'OPENCODE_CONFIG_PROJECT_DISABLE=1 keeps a project plugin from running',
    check: projectPlugin
  },
  { name: 'MCP calls carry _meta["ai.opencode/sessionID"]', check: mcpRouting },
  { name: 'Code Mode execute reports metadata.toolCalls', check: codeMode },
  { name: 'a shell exit code is in metadata.exit', check: shellExit },
  { name: 'a background shell reports metadata.shellID and pid', check: backgroundShell }
]
