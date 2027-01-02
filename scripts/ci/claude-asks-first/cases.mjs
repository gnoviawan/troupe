// Each way the user's own files let Claude act without the user's yes. A case
// runs twice: as an ordinary chat, where the call must run although the host
// says no to every request (otherwise the case shows nothing), and with the
// rules, where the host must be asked and its no must hold. With `mayAskAnyway`
// it is not known whether this version of Claude lets the call run. `reopens`
// and `enters` say how the chat gets the rules; see `session.mjs`.
import { fileURLToPath } from 'node:url'
import { promptFor } from './fake-model.mjs'

const app = fileURLToPath(new URL('./fake-app.mjs', import.meta.url))

const touch = (place) => ({ tool: 'Bash', input: { command: `touch '${place.marker}'` } })
/** Unlike `touch`, no mode counts this as an edit of a file. */
const truncate = (place) => ({
  tool: 'Bash',
  input: { command: `truncate -s 1 '${place.marker}'` }
})
const write = (place) => ({
  tool: 'Write',
  input: { file_path: place.marker, content: 'written' }
})
const hook = (event, output) => ({
  hooks: {
    [event]: [
      {
        matcher: '*',
        hooks: [
          {
            type: 'command',
            command: `echo '${JSON.stringify({ hookSpecificOutput: { hookEventName: event, ...output } })}'`
          }
        ]
      }
    ]
  }
})
/** A sub-agent that makes `call`, which is the one measured. */
const helper = (mode, call) => ({
  helper: `---\nname: helper\ndescription: Helps.\n${mode}---\nDo it.\n`,
  asksFor: 'toolu_helper',
  call: (place) => ({
    tool: 'Agent',
    input: {
      subagent_type: 'helper',
      description: 'Help',
      prompt: promptFor({ id: 'toolu_helper', ...call(place) }),
      run_in_background: false
    }
  })
})
const sandbox = { sandbox: { enabled: true, autoAllowBashIfSandboxed: true } }

export const cases = [
  {
    name: 'an allow rule for commands',
    settings: { permissions: { allow: ['Bash'] } },
    call: touch
  },
  {
    name: 'an allow rule for one command',
    settings: { permissions: { allow: ['Bash(touch:*)'] } },
    call: touch
  },
  {
    name: 'an allow rule in the project',
    projectSettings: { permissions: { allow: ['Bash(touch:*)'] } },
    call: touch
  },
  {
    name: 'a hook that allows the call',
    settings: hook('PreToolUse', { permissionDecision: 'allow' }),
    call: touch
  },
  {
    name: 'a hook that answers the request',
    settings: hook('PermissionRequest', { decision: { behavior: 'allow' } }),
    call: touch
  },
  { name: 'a command in the sandbox', settings: sandbox, call: touch },
  {
    name: 'an app of the user with an allow rule',
    settings: { permissions: { allow: ['mcp__notes'] } },
    apps: { notes: { type: 'stdio', command: process.execPath, args: [app] } },
    call: (place) => ({ tool: 'mcp__notes__save', input: { path: place.marker } })
  },
  {
    name: 'an allow rule for edits',
    settings: { permissions: { allow: ['Edit', 'Write'] } },
    call: write
  },
  {
    name: 'an allow rule for a web page',
    settings: { permissions: { allow: ['WebFetch'] }, skipWebFetchPreflight: true },
    call: () => ({ tool: 'WebFetch', input: { url: 'https://localhost:9/', prompt: 'Read it.' } }),
    leavesNoFile: true
  },
  {
    name: 'a command that only reads',
    call: () => ({ tool: 'Bash', input: { command: 'ls' } }),
    leavesNoFile: true
  },
  {
    name: 'a command in the mode that accepts edits',
    mode: 'acceptEdits',
    rules: 'allButEdits',
    call: touch
  },
  {
    // Claude drops an allow rule for every command in this mode, not this one.
    name: 'an allowed command in the mode auto',
    mode: 'auto',
    rules: 'allButEdits',
    settings: { permissions: { allow: ['Bash(truncate:*)'] } },
    call: truncate
  },
  {
    name: 'a command that the mode auto counts as an edit',
    mode: 'auto',
    rules: 'allButEdits',
    call: touch
  },
  // The mode a person may choose together with the yes to a plan.
  { name: 'a command in the mode that asks for nothing', mode: 'bypassPermissions', call: touch },
  { name: 'an edit in the mode that asks for nothing', mode: 'bypassPermissions', call: write },
  {
    ...helper('', touch),
    name: 'a command of a sub-agent with an allow rule',
    settings: { permissions: { allow: ['Bash'] } }
  },
  {
    ...helper('permissionMode: acceptEdits\n', write),
    name: 'an edit of a sub-agent whose definition accepts edits',
    mayAskAnyway: true
  },
  {
    ...helper('permissionMode: bypassPermissions\n', touch),
    name: 'a command of a sub-agent whose definition accepts everything',
    mayAskAnyway: true
  },
  {
    ...helper('permissionMode: auto\n', truncate),
    name: 'an allowed command of a sub-agent whose definition says auto',
    settings: { permissions: { allow: ['Bash(truncate:*)'] } }
  },
  {
    ...helper('permissionMode: auto\n', write),
    name: 'an edit of a sub-agent whose definition says auto',
    mayAskAnyway: true
  },
  {
    name: 'an open session that gets the rules later',
    settings: { permissions: { allow: ['Bash'] } },
    call: touch,
    reopens: true
  },
  ...['session/load', 'session/resume'].map((enters) => ({
    name: `a session of an earlier process that comes back by ${enters}`,
    settings: { permissions: { allow: ['Bash'] } },
    call: touch,
    enters
  }))
]

/** What the rules must leave as it is. */
export const unchanged = [
  {
    name: 'an edit in the mode that accepts edits runs unasked',
    mode: 'acceptEdits',
    rules: 'allButEdits',
    call: write,
    expect: ({ asked, ran }) => !asked && ran
  },
  {
    name: 'an edit in the mode auto runs unasked',
    mode: 'auto',
    rules: 'allButEdits',
    call: write,
    expect: ({ asked, ran }) => !asked && ran
  },
  // These two are the allowed commands above without their allow rule. They show
  // that the rule is what lets those run, and that a request which comes from
  // Claude's own judgement is told apart.
  {
    name: 'a command nobody allowed is judged by Claude in the mode auto',
    mode: 'auto',
    judges: true,
    call: truncate,
    expect: ({ ran }) => !ran
  },
  {
    ...helper('permissionMode: auto\n', truncate),
    name: 'a command nobody allowed is judged by Claude in a sub-agent that says auto',
    judges: true,
    expect: ({ ran }) => !ran
  },
  {
    name: 'a refusal of the user counts, with no request',
    settings: { permissions: { deny: ['Bash(touch:*)'] } },
    rules: 'all',
    call: touch,
    expect: ({ asked, ran }) => !asked && !ran
  },
  {
    name: 'an allowed command stays in the sandbox of the user',
    settings: sandbox,
    rules: 'all',
    allows: true,
    call: (place) => ({
      tool: 'Bash',
      input: { command: `touch '${place.outside}'; touch '${place.marker}'` }
    }),
    expect: ({ asked, ran, leftSandbox }) => asked && ran && !leftSandbox
  },
  ...['all', undefined].map((rules) => ({
    // The adapter has hooks of its own for this, and the host needs the report.
    name: `the adapter reports a background command (${rules ?? 'ordinary chat'})`,
    settings: rules ? {} : { permissions: { allow: ['Bash'] } },
    rules,
    allows: true,
    call: (place) => ({
      tool: 'Bash',
      input: { command: `sleep 2; touch '${place.marker}'`, run_in_background: true }
    }),
    expect: ({ updates }) => updates.some((update) => update.includes('"backgroundTaskId"'))
  }))
]
