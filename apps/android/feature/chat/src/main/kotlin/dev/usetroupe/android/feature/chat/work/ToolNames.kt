package dev.usetroupe.android.feature.chat.work

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/*
 * Human titles for tool calls whose ACP kind says nothing, ported from
 * `components/chat/tool-call-names.ts` (and `tool-call-format.ts` for the icon names).
 */

/** A stable icon name per tool (`ToolIconName`, `tool-call-format.ts:15-30`). */
enum class ToolIconName { Read, Create, Edit, Delete, Move, Search, Execute, Think, Fetch, Switch, Agent, Question, Chat, Mcp, Skill, Tool, Stopped }

/** A tool name split into its MCP server (null for an agent's own tool) and tool. */
data class ToolName(val server: String?, val tool: String, val loose: Boolean)

/** What a named tool reads as (`HumanToolTitle`). */
data class HumanToolTitle(val verb: String, val primary: String, val detail: String?, val icon: ToolIconName)

private class NamedTool(
    val running: String,
    val done: String,
    val icon: ToolIconName,
    val primary: (JsonObject?) -> String = { "" },
)

private val TROUPE_SERVERS = setOf("troupe", "termul")

private fun text(input: JsonObject?, key: String): String {
    val value = input?.get(key)
    return if (value is JsonPrimitive && value.isString) value.content.trim() else ""
}

private fun taskTitles(input: JsonObject?): String {
    val tasks = input?.get("tasks") as? JsonArray ?: return ""
    return tasks.map { text(it as? JsonObject, "title") }.filter { it.isNotEmpty() }.joinToString(", ")
}

private val TROUPE_TOOLS: Map<String, NamedTool> = mapOf(
    "ask_user" to NamedTool("Asking", "Asked", ToolIconName.Question) { text(it, "question") },
    "subagent_start" to NamedTool("Starting sub-agent", "Started sub-agent", ToolIconName.Agent) {
        text(it, "title").ifEmpty { text(it, "agent") }
    },
    "subagent_list_agents" to NamedTool("Listing sub-agents", "Listed sub-agents", ToolIconName.Agent),
    "subagent_send" to NamedTool("Messaging sub-agent", "Messaged sub-agent", ToolIconName.Agent),
    "subagent_wait" to NamedTool("Waiting for sub-agent", "Waited for sub-agent", ToolIconName.Agent),
    "subagent_status" to NamedTool("Checking sub-agents", "Checked sub-agents", ToolIconName.Agent),
    "subagent_stop" to NamedTool("Stopping sub-agent", "Stopped sub-agent", ToolIconName.Agent),
    "subagent_answer" to NamedTool("Answering sub-agent", "Answered sub-agent", ToolIconName.Agent),
    "subagent_task_create" to NamedTool(
        "Creating sub-agent tasks",
        "Created sub-agent tasks",
        ToolIconName.Agent,
        ::taskTitles,
    ),
    "subagent_task_list" to NamedTool("Listing sub-agent tasks", "Listed sub-agent tasks", ToolIconName.Agent),
    "subagent_task_cancel" to NamedTool("Cancelling sub-agent task", "Cancelled sub-agent task", ToolIconName.Agent),
    "message_parent" to NamedTool("Messaging parent chat", "Messaged parent chat", ToolIconName.Chat),
    "start_chat" to NamedTool("Starting chat", "Started chat", ToolIconName.Chat) { text(it, "title") },
    "send_to_chat" to NamedTool("Messaging chat", "Messaged chat", ToolIconName.Chat),
    "read_chat" to NamedTool("Reading chat", "Read chat", ToolIconName.Chat),
    "list_started_chats" to NamedTool("Listing chats", "Listed chats", ToolIconName.Chat),
    "set_session_title" to NamedTool("Naming chat", "Named chat", ToolIconName.Chat) { text(it, "title") },
    "mcp_install" to NamedTool("Installing MCP server", "Installed MCP server", ToolIconName.Mcp),
    "browser" to NamedTool("Using browser", "Used browser", ToolIconName.Fetch) { text(it, "action") },
)

/** `select:A,B` loads tools A and B by name; anything else is a search. */
private fun toolSearchPrimary(input: JsonObject?): String {
    val query = text(input, "query")
    if (!query.startsWith("select:")) return query
    return query.removePrefix("select:").split(',').map { it.trim() }.filter { it.isNotEmpty() }.joinToString(", ")
}

private val NATIVE_TOOLS: Map<String, NamedTool> = mapOf(
    "ToolSearch" to NamedTool("Loading tools", "Loaded tools", ToolIconName.Search, ::toolSearchPrimary),
    "Skill" to NamedTool("Using skill", "Used skill", ToolIconName.Skill) { text(it, "skill") },
    "ListMcpResourcesTool" to NamedTool("Listing MCP resources", "Listed MCP resources", ToolIconName.Mcp),
    "ReadMcpResourceTool" to NamedTool("Reading MCP resource", "Read MCP resource", ToolIconName.Mcp) {
        text(it, "uri")
    },
    "BashOutput" to NamedTool("Reading command output", "Read command output", ToolIconName.Execute),
    "KillShell" to NamedTool("Stopping command", "Stopped command", ToolIconName.Execute),
    "KillBash" to NamedTool("Stopping command", "Stopped command", ToolIconName.Execute),
)

private val IDENT = Regex("[A-Za-z0-9_-]+")
private val MCP_NAME = Regex("mcp__(.+?)__(.+)")
private val COLON_NAME = Regex("([A-Za-z0-9_-]+):\\s*([A-Za-z0-9_-]+)")
private val GEMINI_NAME = Regex("([A-Za-z0-9_-]+) \\(([A-Za-z0-9_-]+) MCP Server\\)")
private val DOTTED_NAME = Regex("(troupe|termul)\\.([A-Za-z0-9_-]+)", RegexOption.IGNORE_CASE)
private val SEPARATORS = Regex("[_-]+")

/** `mcp__server__tool`, `server: tool`, `tool (server MCP Server)`, `troupe.tool` or a native name. */
private fun parseName(raw: String): ToolName? {
    val name = raw.trim()
    MCP_NAME.matchEntire(name)?.let { return ToolName(it.groupValues[1], it.groupValues[2], loose = false) }
    COLON_NAME.matchEntire(name)?.let { return ToolName(it.groupValues[1], it.groupValues[2], loose = true) }
    GEMINI_NAME.matchEntire(name)?.let { return ToolName(it.groupValues[2], it.groupValues[1], loose = false) }
    DOTTED_NAME.matchEntire(name)?.let { return ToolName(it.groupValues[1], it.groupValues[2], loose = false) }
    if (name in NATIVE_TOOLS) return ToolName(null, name, loose = false)
    return null
}

/** The call's tool name: Claude's `_meta.claudeCode.toolName`, else its title (`toolCallName`). */
fun toolCallName(call: WorkToolCall): ToolName? {
    val claude = call.meta.asRecord()?.get("claudeCode").asRecord()
    val metaName = (claude?.get("toolName") as? JsonPrimitive)?.takeIf { it.isString }?.content
    for (candidate in listOf(metaName, call.title)) {
        if (candidate == null) continue
        parseName(candidate)?.let { return it }
    }
    return null
}

/** The Troupe MCP tool a call ran (`ask_user`, `subagent_start`...), or null (`troupeToolName`). */
fun troupeToolName(call: WorkToolCall): String? {
    val name = toolCallName(call) ?: return null
    return if (name.server != null && name.server.lowercase() in TROUPE_SERVERS) name.tool else null
}

/** `create_issue` -> "Create issue". */
private fun sentence(tool: String): String =
    tool.replace(SEPARATORS, " ").trim().lowercase().replaceFirstChar { it.uppercaseChar() }

/**
 * The human title of an untyped tool call, or null to keep the agent's own title
 * (`humanToolTitle`, `tool-call-names.ts:169-196`).
 */
fun humanToolTitle(call: WorkToolCall, running: Boolean): HumanToolTitle? {
    val name = toolCallName(call) ?: return null
    if (!IDENT.matches(name.tool)) return null
    val input = call.rawInput.asRecord()
    val troupe = name.server != null && name.server.lowercase() in TROUPE_SERVERS
    val known = when {
        name.server == null -> NATIVE_TOOLS[name.tool]
        troupe -> TROUPE_TOOLS[name.tool]
        else -> null
    }
    if (known != null) {
        val verb = if (running) known.running else known.done
        val primary = known.primary(input)
        // With nothing to name, the phrase itself is the row's subject.
        return if (primary.isNotEmpty()) {
            HumanToolTitle(verb, primary, null, known.icon)
        } else {
            HumanToolTitle("", verb, null, known.icon)
        }
    }
    if (name.server == null) return null
    if (troupe) return HumanToolTitle("", sentence(name.tool), null, ToolIconName.Mcp)
    // A one-word `server: tool` title may be prose; only a snake/kebab tool reads as a tool.
    if (name.loose && !name.tool.contains('_') && !name.tool.contains('-')) return null
    return HumanToolTitle("", sentence(name.tool), name.server, ToolIconName.Mcp)
}

/** Icon by ACP kind; unknown is the generic tool (`kindIcon`, `tool-call-format.ts:33-56`). */
fun kindIcon(kind: String?): ToolIconName = when (kind) {
    "read" -> ToolIconName.Read
    "edit" -> ToolIconName.Edit
    "delete" -> ToolIconName.Delete
    "move" -> ToolIconName.Move
    "search" -> ToolIconName.Search
    "execute" -> ToolIconName.Execute
    "think" -> ToolIconName.Think
    "fetch" -> ToolIconName.Fetch
    "switch_mode" -> ToolIconName.Switch
    else -> ToolIconName.Tool
}

/**
 * Subagent calls get the robot; a kind with no icon takes its recognized tool name's icon; else
 * the kind's (`toolIconName`, `tool-call-format.ts:64-69`).
 */
fun toolIconName(call: WorkToolCall): ToolIconName {
    if (call.isSubagentCall || call.subagentControl) return ToolIconName.Agent
    val icon = kindIcon(call.kind?.value)
    if (icon != ToolIconName.Tool) return icon
    return humanToolTitle(call, running = false)?.icon ?: ToolIconName.Tool
}
