// Troupe's Pi extension. `launcher.mjs` starts Pi with it and answers what it
// asks. It gives the session the MCP servers and the system prompt Troupe sent,
// asks before a tool runs when the session's mode says so, and takes the
// folder trust decision Troupe holds.

import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const config = JSON.parse(fs.readFileSync(process.env.TROUPE_PI_SESSION, 'utf8'))
const MARK = `troupe-bridge:${config.mark}:`

const KINDS = {
  read: 'read',
  grep: 'search',
  find: 'search',
  ls: 'search',
  edit: 'edit',
  write: 'edit',
  bash: 'execute',
  powershell: 'execute'
}

// Tools that only look up or run other tools. Each call they make is judged.
const ROUTERS = new Set(['tool_search', 'codemode'])

// Host tools that change nothing outside the chat.
const FREE_HOST_TOOLS = new Set([
  'set_session_title',
  'plan',
  'ask_user',
  'read_chat',
  'read_canvas_guide',
  'read_cards_guide',
  'get_canvas_style',
  'automation_guide',
  'comu_guide',
  'subagent_list_agents',
  'subagent_wait',
  'subagent_status',
  'subagent_task_list',
  'message_parent',
  'crew_hand_off',
  'crew_routine_propose'
])

const PROTECTED = new Set([
  '.git', '.github', '.husky', '.claude', '.codex', '.gemini', '.cursor', '.agents',
  '.vscode', '.idea', '.termul', '.grok', '.pi', '.mcp.json', '.npmrc', '.netrc'
])

/** The path a Pi tool opens for `input`. */
function resolveToolPath(input, cwd) {
  let p = input
  if (process.platform === 'win32' && !p.startsWith('//') && !p.includes('\\')) {
    const m = p.match(/^\/(?:mnt\/|cygdrive\/)?([a-z])(?:\/(.*))?$/i)
    if (m) p = `${m[1].toUpperCase()}:\\${(m[2] ?? '').replaceAll('/', '\\')}`
  }
  if (p === '~') p = os.homedir()
  else if (p.startsWith('~/') || (process.platform === 'win32' && p.startsWith('~\\'))) {
    p = path.join(os.homedir(), p.slice(2))
  } else if (p.startsWith('file://')) p = fileURLToPath(p)
  return path.resolve(cwd, p)
}

/** Where `p` leads. `null` for a link that leads nowhere. */
function real(p) {
  const rest = []
  for (let at = p; ; ) {
    try {
      return path.join(fs.realpathSync(at), ...rest.reverse())
    } catch {
      if (fs.lstatSync(at, { throwIfNoEntry: false })?.isSymbolicLink()) return null
      const up = path.dirname(at)
      if (up === at) return p
      rest.push(path.basename(at))
      at = up
    }
  }
}

const same = (a, b) => (real(a) ?? a) === (real(b) ?? b)

/** Whether an edit of `file` stays in the project and off its configuration. */
function plainProjectFile(file, cwd) {
  const target = real(file)
  if (!target) return false
  const rel = path.relative(real(cwd) ?? cwd, target)
  if (!rel || rel.startsWith('..') || path.isAbsolute(rel)) return false
  return !rel.split(path.sep).some((part) => {
    const name = part.toLowerCase().replace(/[. ]+$/, '')
    return PROTECTED.has(name) || name.startsWith('.env')
  })
}

function exists(file) {
  try {
    fs.lstatSync(file)
    return true
  } catch (error) {
    return error?.code !== 'ENOENT'
  }
}

const SPACES = /[\u00A0\u2000-\u200A\u202F\u205F\u3000]/g
const spaced = (p) => p.replace(SPACES, ' ')

function variants(p) {
  const nfd = p.normalize('NFD')
  return [p, p.replace(/ (AM|PM)\./gi, '\u202F$1.'), nfd, p.replace(/'/g, '\u2019'), nfd.replace(/'/g, '\u2019')]
}

/**
 * The one file a tool call is about. Pi before 1.11 drops a leading `@` and
 * replaces Unicode spaces. A judged call is held to this file, so it is
 * spelled as that Pi reads it.
 */
function target(tool, input, cwd) {
  if (config.legacyPaths) {
    let p = spaced(input)
    if (p.startsWith('@')) p = p.slice(1)
    const file = resolveToolPath(p, cwd)
    if (tool !== 'read') return file
    return variants(file).find(exists) ?? file
  }
  const file = resolveToolPath(input, cwd)
  if (tool === 'write') return file
  const given = input.startsWith('file://') ? file : input
  for (const form of [...variants(given), ...variants(spaced(given))]) {
    const found = resolveToolPath(form, cwd)
    if (exists(found)) return found
  }
  return file
}

/**
 * A spelling of `file` that Pi opens as `file`. Older Pi replaces the Unicode
 * spaces of an absolute path, but not those of `cwd` or of a file URL.
 */
function pinned(tool, file, cwd) {
  const opens = (spelling) => target(tool, spelling, cwd) === file
  if (opens(file)) return file
  if (!config.legacyPaths) return null
  const below = `.${path.sep}${path.relative(cwd, file)}`
  return [below, pathToFileURL(file).href].find(opens) ?? null
}

const plainName = (part) => part.toLowerCase().replace(/[. ]+$/, '')

/** Whether `file` is in a `.pi` folder below `cwd`. */
function inPiFolder(file, cwd) {
  const below = (root, f) => path.relative(root, f).split(path.sep)
  return [...below(cwd, file), ...below(real(cwd) ?? cwd, real(file) ?? file)].some((part) => plainName(part) === '.pi')
}

export default function troupe(pi) {
  const ask = async (ctx, body, signal) => {
    const answer = await ctx.ui.input(MARK + JSON.stringify(body), '', signal ? { signal } : undefined)
    if (answer === undefined) return null
    try {
      return JSON.parse(answer)
    } catch {
      return null
    }
  }

  let hostPrefix = null
  const given = []
  for (const server of config.servers ?? []) {
    try {
      pi.registerMcpServer(server.name, server.config)
      const prefix = `mcp__${server.name.replaceAll('-', '_')}__`
      given.push(prefix)
      if (server.host) hostPrefix = prefix
    } catch (error) {
      process.stderr.write(`troupe: MCP server ${server.name} was not added: ${error?.message ?? error}\n`)
    }
  }

  pi.on('project_trust', (event) => {
    const trust = config.trust
    if (!trust || !same(path.resolve(event.cwd), path.resolve(trust.cwd))) return { trusted: 'undecided' }
    return { trusted: trust.trusted ? 'yes' : 'no', remember: trust.remember === true }
  })

  if (config.systemPrompt) {
    pi.on('before_agent_start', (event) => {
      const options = event.systemPromptOptions
      if (options?.sections) {
        options.sections.troupe = config.systemPrompt
        return undefined
      }
      return { systemPrompt: `${event.systemPrompt}\n\n${config.systemPrompt}` }
    })
  }

  // Pi reads no command until this handler returns, so it does not wait.
  pi.on('session_start', (_event, ctx) => {
    void ask(ctx, { op: 'ready', trusted: ctx.isProjectTrusted?.() ?? false })
  })

  pi.on('tool_call', async (event, ctx) => {
    try {
      const name = event.toolName
      const info = pi.getAllTools().find((tool) => tool.name === name)
      const source = info?.sourceInfo?.path ?? ''
      const builtin = source === `builtin:${name}`
      if (ROUTERS.has(name) && source.startsWith('builtin:')) return undefined
      const kind = (builtin && KINDS[name]) || 'other'
      if (config.strict) {
        const offered = builtin ? config.tools.includes(name) : source === 'builtin:mcp' && given.some((p) => name.startsWith(p))
        if (!offered) return { block: true, reason: 'This tool is off limits in this session.' }
      }
      const host = hostPrefix && source === 'builtin:mcp' && name.startsWith(hostPrefix) ? name.slice(hostPrefix.length) : null
      if (host && !config.strict && FREE_HOST_TOOLS.has(host)) return undefined

      let file = null
      let files = []
      if (kind === 'read' || kind === 'search' || kind === 'edit') {
        const given = typeof event.input?.path === 'string' && event.input.path ? event.input.path : '.'
        file = target(name, given, ctx.cwd)
        files = [file]
      }
      if (config.strict && files.some((f) => inPiFolder(f, ctx.cwd))) {
        return { block: true, reason: 'Pi configuration is off limits in this session.' }
      }
      const verdict = await ask(
        ctx,
        {
          op: 'gate',
          id: event.toolCallId,
          tool: name,
          kind,
          files,
          plain: kind === 'edit' && files.every((f) => plainProjectFile(f, ctx.cwd)),
          input: event.input ?? {}
        },
        ctx.signal
      )
      if (verdict?.allow === true) {
        // What was judged is what runs.
        if (file && verdict.pin) {
          const spelling = pinned(name, file, ctx.cwd)
          if (!spelling) return { block: true, reason: 'Troupe cannot check this path in this version of Pi.' }
          event.input.path = spelling
          if (event.input.path !== spelling) return { block: true, reason: 'Troupe cannot check this path.' }
        }
        return undefined
      }
      return { block: true, reason: verdict?.reason || 'The user did not allow this tool call.' }
    } catch (error) {
      return { block: true, reason: `Troupe could not check this tool call: ${error?.message ?? error}` }
    }
  })
}
