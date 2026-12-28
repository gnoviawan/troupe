package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.ChatActivityState
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.NewSessionOutcome
import dev.usetroupe.android.core.model.PersistedSessionSummary
import dev.usetroupe.android.core.model.ProjectList
import dev.usetroupe.android.core.model.SessionConfigOption
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionEvents
import dev.usetroupe.android.core.model.SessionSnapshot
import dev.usetroupe.android.core.model.SpawnOutcome
import dev.usetroupe.android.core.model.TroupeJson
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsAgentSummary
import dev.usetroupe.android.core.model.WsCodec
import dev.usetroupe.android.core.model.WsEvent
import dev.usetroupe.android.core.model.WsEventType
import dev.usetroupe.android.core.model.WsWatchFrame
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

/**
 * Recorded frames for the golden tests. Every payload below is copied from
 * `crates/troupe-protocol/fixtures/` (`ws-event.json`, `ws-reply.json`, `handwritten.json`), with
 * ids shortened only where noted; the fixture label is in each constant's name so the source is
 * checkable. No test reads the fixture directory: `apps/android/core/data` has no fixtures path.
 */
object Fixtures {
    val AGENT: String = "e57cf051-ca37-42f1-ba67-7be8bfeb93c0"
    val CHAT: String = "sess-b9ac9edb"
    val TURN: String = "fixture-turn-1"

    /** `ws-event.json` `session_created`, seq 1. */
    val SESSION_CREATED: String =
        """{"sid":"sess-b9ac9edb","seq":1,"type":"session_created","payload":{"agentId":"$AGENT","sessionId":"$CHAT"}}"""

    /** `ws-event.json` `user_prompt`, seq 2. */
    val USER_PROMPT: String =
        """{"sid":"sess-b9ac9edb","seq":2,"type":"user_prompt","payload":{"agentId":"$AGENT","sessionId":"$CHAT","turnId":"$TURN","content":[{"type":"text","text":"record fixtures"}]}}"""

    /** `ws-event.json` `plan_update`, seq 5 (five entries, the fourth in progress). */
    val PLAN_UPDATE: String =
        """{"sid":"sess-b9ac9edb","seq":5,"type":"plan_update","payload":{"agentId":"$AGENT","sessionId":"$CHAT","plan":{"entries":[""" +
            """{"content":"Read the auth module","priority":"high","status":"completed"},""" +
            """{"content":"Add the token store","priority":"high","status":"completed"},""" +
            """{"content":"Wire the session refresh","priority":"medium","status":"completed"},""" +
            """{"content":"Cover login with tests","priority":"medium","status":"in_progress"},""" +
            """{"content":"Update the changelog","priority":"low","status":"pending"}]}}}"""

    /** `ws-event.json` `tool_call`, seq 6: an edit whose diff adds ten lines. */
    val TOOL_CALL: String =
        """{"sid":"sess-b9ac9edb","seq":6,"type":"tool_call","payload":{"agentId":"$AGENT","sessionId":"$CHAT","toolCall":{"toolCallId":"fake-edit-1","title":"Edit src/auth.ts","kind":"edit","status":"completed","content":[{"type":"diff","path":"src/auth.ts","newText":"auth1\nauth2\nauth3\nauth4\nauth5\nauth6\nauth7\nauth8\nauth9\nauth10"}],"locations":[{"path":"src/auth.ts"}]}}}"""

    /** `ws-event.json` `permission_request`, seq 9: three options, `allow-once` present. */
    val PERMISSION_REQUEST: String =
        """{"sid":"sess-b9ac9edb","seq":9,"type":"permission_request","payload":{"agentId":"$AGENT","sessionId":"$CHAT","requestId":"perm-fixture","toolCall":{"toolCallId":"fake-perm-1","kind":"execute","status":"pending","title":"npm test -- auth"},"options":[{"optionId":"reject-once","name":"Reject","kind":"reject_once"},{"optionId":"allow-always","name":"Always allow","kind":"allow_always"},{"optionId":"allow-once","name":"Allow once","kind":"allow_once"}],"turnId":"$TURN"}}"""

    /** `ws-event.json` `message_chunk`, seq 10: an agent text chunk with no `messageId`. */
    val MESSAGE_CHUNK: String =
        """{"sid":"sess-b9ac9edb","seq":10,"type":"message_chunk","payload":{"agentId":"$AGENT","sessionId":"$CHAT","role":"agent","content":{"type":"text","text":"chunk-1 t=0s"}}}"""

    /** `ws-event.json` `prompt_complete`, seq 26: `end_turn` for [TURN]. */
    val PROMPT_COMPLETE: String =
        """{"sid":"sess-b9ac9edb","seq":26,"type":"prompt_complete","payload":{"agentId":"$AGENT","sessionId":"$CHAT","stopReason":"end_turn","turnId":"$TURN"}}"""

    /** `ws-event.json` `agent_working`, seq 27. */
    val AGENT_WORKING: String =
        """{"sid":"sess-b9ac9edb","seq":27,"type":"agent_working","payload":{"agentId":"$AGENT","sessionId":"$CHAT","working":true}}"""

    /** `handwritten.json` `agent_error`: a non-fatal provider failure. */
    val AGENT_ERROR: String =
        """{"sid":"sess-fixture","seq":7,"type":"agent_error","payload":{"agentId":"agent-fixture","sessionId":"sess-fixture","message":"Upstream quota reached","code":-32000,"providerCode":"provider_quota_exceeded"}}"""

    /** `handwritten.json` `session_info_update`: a title set. */
    val SESSION_INFO_TITLE: String =
        """{"sid":"sess-fixture","seq":7,"type":"session_info_update","payload":{"agentId":"agent-fixture","sessionId":"sess-fixture","title":"Fix the login redirect"}}"""

    /** `handwritten.json` `local_title_generated`. */
    val LOCAL_TITLE: String =
        """{"sid":"sess-fixture","seq":7,"type":"local_title_generated","payload":{"sessionId":"sess-fixture","title":"Fix the login redirect"}}"""

    /** `handwritten.json` `permission_resolved`, seq 8. */
    val PERMISSION_RESOLVED: String =
        """{"sid":"sess-fixture","seq":8,"type":"permission_resolved","payload":{"agentId":"agent-fixture","sessionId":"sess-fixture","requestId":"perm-fixture","answeredBy":"claude-code"}}"""

    /** `ws-reply.json` `get_session_payload_tail`, trimmed to the fields the transcript reads. */
    val HISTORY_TAIL: String =
        """{"id":"req-40","ok":true,"payload":{"metadata":{"id":"sess-b9ac9edb","agentId":"$AGENT","agentConfigId":"fake-longrun","title":"Record fixtures…","cwd":"/fixture/work/proj-a","projectId":"fixture-proj-a","createdAt":1795449252177,"lastActivityAt":1795449259976,"messageCount":2,"lastSeq":62,"logEpoch":"e07754a6-7529-42cf-9d37-1f82a4298cc2","status":"active","turnActive":false},"messages":[""" +
            """{"id":"snapshot:agent:55","role":"agent","blocks":[{"type":"text","text":"final answer"}],"streaming":false,"timestamp":1795449259126,"seq":55},""" +
            """{"id":"snapshot:agent:62","role":"agent","blocks":[{"type":"text","text":"[ANSWERED elicitation cancel]"}],"streaming":false,"timestamp":1795449259976,"seq":62}],""" +
            """"switches":[],"toolCalls":[""" +
            """{"toolCallId":"fake-edit-1","kind":"edit","status":"completed","locations":[{"path":"src/auth.ts"}],"diffStat":{"added":10,"removed":0},"seq":6,"timestamp":1795449252418,"restoredSummary":true},""" +
            """{"toolCallId":"fake-edit-3","kind":"edit","status":"completed","locations":[{"path":"src/token.ts"}],"diffStat":{"added":3,"removed":2},"seq":8,"timestamp":1795449252419,"restoredSummary":true}]}}"""

    /** A tail that is the whole of a short chat: the user's message and the answer. */
    val HISTORY_WHOLE: String =
        """{"id":"req-43","ok":true,"payload":{"metadata":{"id":"sess-b9ac9edb","agentId":"$AGENT","title":"A short chat","messageCount":2,"lastSeq":62,"logEpoch":"e07754a6-7529-42cf-9d37-1f82a4298cc2","status":"active","turnActive":false},"messages":[""" +
            """{"id":"user:seq-3","role":"user","blocks":[{"type":"text","text":"a question"}],"streaming":false,"timestamp":1,"seq":3},""" +
            """{"id":"snapshot:agent:55","role":"agent","blocks":[{"type":"text","text":"the whole answer"}],"streaming":false,"timestamp":2,"seq":55}]}}"""

    /** `ws-reply.json` `get_session_payload_before`: trimmed metadata, an empty page, not exhausted. */
    val HISTORY_BEFORE: String =
        """{"id":"req-41","ok":true,"payload":{"metadata":{"id":"sess-b9ac9edb","messageCount":1,"lastSeq":62},"messages":[],"exhausted":false}}"""

    /** A `_before` page with one earlier user turn, exhausted. */
    val HISTORY_BEFORE_LAST: String =
        """{"id":"req-41","ok":true,"payload":{"metadata":{"id":"sess-b9ac9edb","messageCount":1,"lastSeq":62},"messages":[""" +
            """{"id":"user:seq-3","role":"user","blocks":[{"type":"text","text":"earlier question"}],"streaming":false,"timestamp":1,"seq":3}],""" +
            """"exhausted":true}}"""

    /** The page above [HISTORY_TAIL] with the calls made between its messages. */
    val HISTORY_BEFORE_WITH_CALLS: String =
        """{"id":"req-42","ok":true,"payload":{"metadata":{"id":"sess-b9ac9edb","messageCount":2,"lastSeq":62},"messages":[""" +
            """{"id":"user:seq-7","role":"user","blocks":[{"type":"text","text":"fix the token"}],"streaming":false,"timestamp":1,"seq":7},""" +
            """{"id":"snapshot:agent:10","role":"agent","blocks":[{"type":"text","text":"done"}],"streaming":false,"timestamp":3,"seq":10}],""" +
            """"toolCalls":[""" +
            """{"toolCallId":"fake-edit-3","title":"Edit src/token.ts","kind":"edit","status":"completed","locations":[{"path":"src/token.ts"}],"diffStat":{"added":3,"removed":2},"seq":8,"timestamp":2,"restoredSummary":false},""" +
            """{"toolCallId":"run-1","title":"bun test","kind":"execute","status":"completed","seq":9,"timestamp":2,"restoredSummary":false}],""" +
            """"exhausted":false}}"""

    /** A `recover_session_snapshot` reply body, for a `Reset`. */
    val SNAPSHOT: String =
        """{"id":"req-snap","ok":true,"payload":{"sessionId":"sess-b9ac9edb","watermark":12,"headSeq":12,"logEpoch":"epoch-2","events":[""" +
            """{"sid":"sess-b9ac9edb","seq":11,"type":"user_prompt","payload":{"agentId":"$AGENT","sessionId":"$CHAT","turnId":"turn-2","content":[{"type":"text","text":"second question"}]}},""" +
            """{"sid":"sess-b9ac9edb","seq":12,"type":"message_chunk","payload":{"agentId":"$AGENT","sessionId":"$CHAT","role":"agent","content":{"type":"text","text":"recovered answer"}}}""" +
            """]}}"""

    /** `ws-watch.json` `projects.state`, trimmed to two projects. */
    val PROJECTS_STATE: String =
        """{"projects":[{"id":"fixture-proj-a","name":"Proj A","color":"blue","path":"/fixture/work/proj-a","isArchived":false,"isDefault":true},""" +
            """{"id":"fixture-proj-c","name":"Proj C","color":"green","path":"/fixture/work/composer-row-e2e","isArchived":false,"isDefault":false}],""" +
            """"defaultProjectId":"fixture-proj-a"}"""

    /** `ws-watch.json` `chat_activity.state`, keyed by session id. */
    val ACTIVITY_STATE: String =
        """{"sessions":{"sess-b9ac9edb":{"busy":true,"needsYou":false,"unread":true,"turnEnd":{"seq":26,"logEpoch":"e07754a6"},"projectId":"fixture-proj-a"},""" +
            """"sess-da8ce08a":{"busy":false,"needsYou":true,"unread":false,"turnEnd":{"seq":16,"logEpoch":"612fea2d"},"projectId":"fixture-proj-c"}}}"""

    /** `ws-reply.json` `list_agents`, one agent with both `loadSession` and no `resume`. */
    val LIST_AGENTS: String =
        """[{"id":"$AGENT","name":"Fake Longrun","configId":"fake-longrun","namespace":"config:fake-longrun","capabilities":{"loadSession":true,"promptCapabilities":{"image":false,"audio":false,"embeddedContext":false},"mcpCapabilities":{"http":false,"sse":false},"sessionCapabilities":{},"auth":{}},"ownsSession":[],"workingSessions":[],"backgroundCommands":{"revision":0,"sessions":{}}}]"""

    /** `ws-reply.json` `list_persisted_sessions`, two project chats. */
    val LIST_SESSIONS: String =
        """[{"storageKey":"k1","sessionId":"sess-da8ce08a","stableAgentNamespace":"config:fake-longrun","projectId":"fixture-proj-c","cwd":"/fixture/work/composer-row-e2e","title":"subagents","titleSource":"derived_first_message","createdAt":1795449260233,"lastActivityAt":1795449264505,"status":"active","messageCount":3,"toolCount":6,"lastSeq":16,"discovered":false,"resumeEligible":true,"logEpoch":"612fea2d"},""" +
            """{"storageKey":"k2","sessionId":"sess-b9ac9edb","stableAgentNamespace":"config:fake-longrun","projectId":"fixture-proj-a","cwd":"/fixture/work/proj-a","title":"record fixtures","titleSource":"derived_first_message","createdAt":1795449252177,"lastActivityAt":1795449259976,"status":"active","messageCount":9,"toolCount":3,"lastSeq":62,"discovered":false,"resumeEligible":true,"logEpoch":"e07754a6"}]"""

    /** `handwritten.json` `list_persisted_sessions.quick_chat`. */
    val QUICK_CHAT: String =
        """[{"storageKey":"k3","sessionId":"sess-quick","stableAgentNamespace":"config:fake-longrun","projectId":"fixture-proj-a","cwd":"/fixture/home/.troupe/quick-chats/qc-fixture","title":"Quick question","titleSource":"derived_first_message","createdAt":1795449252177,"lastActivityAt":1795449259976,"status":"active","messageCount":2,"toolCount":0,"lastSeq":8,"discovered":false,"resumeEligible":true,"kind":"quick","quickChatId":"qc-fixture"}]"""

    /** `ws-reply.json` `list_acp_catalog`, trimmed to two agents with a ready npx and an install-required binary. */
    val CATALOG: String =
        """{"host":{"os":"linux","arch":"x86_64","runtimes":{"npx":true,"uvx":true,"node":true}},"agents":[""" +
            """{"id":"agoragentic-acp","name":"Agoragentic","version":"1.3.0","description":"Agent marketplace","source":"bundled","distribution":{"npx":{"package":"agoragentic-mcp@1.3.0","args":["--acp"]}},"runtimeRequirements":["npx"],"status":"ready","platformTargets":[]},""" +
            """{"id":"amp-acp","name":"Amp","version":"0.9.0","description":"ACP wrapper for Amp","source":"bundled","distribution":{"binary":{"linux-x86_64":{"cmd":"./amp-acp","archive":"https://example.com/amp.tar.gz"}}},"runtimeRequirements":[],"status":"install-required","platformTargets":[{"os":"linux","arch":"x86_64"}]}]}"""

    /** The `shared/lww/acp/agents` store value: one custom config and one generated registry config. */
    val STORE_AGENTS: String =
        """{"_version":1,"data":[{"id":"fake-longrun","configId":"fake-longrun","name":"Fake Longrun","command":"fake-agent","args":["--acp"],"env":{"FAKE":"1"},"allowTerminal":false},""" +
            """{"id":"acp-registry:agoragentic-acp","configId":"acp-registry:agoragentic-acp","name":"Agoragentic","templateId":"agoragentic-acp","command":"npx","args":["-y","agoragentic-mcp@1.3.0","--acp"],"env":{},"allowTerminal":false}]}"""

    /** A `spawn_agent` reply for [AGENT]. */
    val SPAWN_REPLY: String =
        """{"agentId":"$AGENT","capabilities":{"loadSession":true,"sessionCapabilities":{}},"authMethods":[],"hostAuthReady":false,"stableNamespace":"config:fake-longrun"}"""

    /** A `spawn_agent` reply for an agent with `sessionCapabilities.resume`. */
    val SPAWN_REPLY_RESUME: String =
        """{"agentId":"$AGENT","capabilities":{"loadSession":false,"sessionCapabilities":{"resume":{}}},"authMethods":[],"hostAuthReady":false}"""

    /** A `spawn_agent` reply for an agent that can neither resume nor load. */
    val SPAWN_REPLY_NO_REPLAY: String =
        """{"agentId":"$AGENT","capabilities":{"loadSession":false},"authMethods":[],"hostAuthReady":false}"""

    /** `ws-reply.json` `create_session` payload (`visible_at` is the envelope, not the body). */
    val CREATE_REPLY: String = """{"sessionId":"$CHAT"}"""

    /** `ws-reply.json` `set_config_option`: the whole new option list. */
    val CONFIG_OPTIONS: String =
        """[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"opus-5-5","options":[{"value":"opus-5-5","name":"Opus 5.5"},{"value":"sonnet-5-5","name":"Sonnet 5.5"}]},""" +
            """{"id":"thought_level","name":"Thinking","category":"thought_level","type":"select","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]"""

    /** A `models_update` payload (`handwritten.json`). */
    val MODELS_UPDATE: String =
        """{"sid":"sess-fixture","seq":7,"type":"models_update","payload":{"agentId":"agent-fixture","sessionId":"sess-fixture","models":{"currentModelId":"openrouter:openai/gpt-5","availableModels":[{"modelId":"openrouter:anthropic/claude-sonnet-4","name":"anthropic/claude-sonnet-4"},{"modelId":"openrouter:openai/gpt-5","name":"openai/gpt-5"}]}}}"""

    /** A `mode_update` payload (`ws-event.json`). */
    val MODE_UPDATE: String =
        """{"sid":"sess-da8ce08a","seq":2,"type":"mode_update","payload":{"agentId":"$AGENT","sessionId":"sess-da8ce08a","currentModeId":"plan"}}"""

    /** A `config_options_update` payload (`ws-event.json`). */
    val CONFIG_OPTIONS_UPDATE: String =
        """{"sid":"sess-da8ce08a","seq":3,"type":"config_options_update","payload":{"agentId":"$AGENT","sessionId":"sess-da8ce08a","configOptions":""" + CONFIG_OPTIONS + "}}"

    // ---- decoding ---------------------------------------------------------------------------

    /** Decodes a full event frame exactly as the socket would. */
    fun wire(json: String): WsEvent = WsCodec.decodeServerFrame(json) as WsEvent

    /** The pair the transcript folds: `(seq, typed event)`. */
    fun at(json: String): Pair<Long, SessionEvent> {
        val wire = wire(json)
        return wire.seq to wire.decode()
    }

    /** A hand-written event payload for a case the fixtures do not cover. */
    fun typed(type: WsEventType, payload: String): SessionEvent =
        SessionEvents.decode(type, TroupeJson.parseToJsonElement(payload))

    fun json(text: String): JsonElement = TroupeJson.parseToJsonElement(text)

    fun obj(element: JsonElement): JsonObject = element as JsonObject

    /** Decodes a full watch frame exactly as the socket would. */
    fun watch(json: String): WatchUpdate = (WsCodec.decodeServerFrame(json) as WsWatchFrame).decode()

    fun projects(text: String): ProjectList =
        TroupeJson.decodeFromJsonElement(
            ProjectList.serializer(),
            json(text),
        )

    fun sessions(text: String): List<PersistedSessionSummary> =
        TroupeJson.decodeFromJsonElement(
            ListSerializer(PersistedSessionSummary.serializer()),
            json(text),
        )

    fun activity(text: String): ChatActivityState =
        TroupeJson.decodeFromJsonElement(
            ChatActivityState.serializer(),
            json(text),
        )

    fun agents(text: String): List<WsAgentSummary> =
        TroupeJson.decodeFromJsonElement(
            ListSerializer(WsAgentSummary.serializer()),
            json(text),
        )

    fun spawn(text: String): SpawnOutcome =
        TroupeJson.decodeFromJsonElement(
            SpawnOutcome.serializer(),
            json(text),
        )

    fun create(text: String): NewSessionOutcome =
        TroupeJson.decodeFromJsonElement(
            NewSessionOutcome.serializer(),
            json(text),
        )

    fun configOptions(text: String): List<SessionConfigOption> =
        TroupeJson.decodeFromJsonElement(
            ListSerializer(SessionConfigOption.serializer()),
            json(text),
        )

    fun snapshot(text: String): SessionSnapshot =
        TroupeJson.decodeFromJsonElement(
            SessionSnapshot.serializer(),
            (obj(json(text))["payload"] ?: error("reply has no payload")),
        )

    fun history(text: String): MaterializedSessionPayload {
        val reply = json(text)
        val payload = (reply as JsonObject)["payload"] ?: error("reply has no payload")
        return TroupeJson.decodeFromJsonElement(MaterializedSessionPayload.serializer(), payload)
    }
}
