package dev.usetroupe.android.bench

import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.DiffStat
import dev.usetroupe.android.core.model.MaterializedChatMessage
import dev.usetroupe.android.core.model.MaterializedSessionPayload
import dev.usetroupe.android.core.model.MaterializedToolCallSummary
import dev.usetroupe.android.core.model.PersistedSessionStatus
import dev.usetroupe.android.core.model.PersistedSessionSummary
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.core.model.ProjectList
import dev.usetroupe.android.core.model.ProjectSummary
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.SessionPayloadMetadata
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolKind

/**
 * The benchmark host's data: one project and a handful of chats, every byte derived from the chat
 * index, so two runs page exactly the same transcript.
 *
 * - [LONG_TITLE]: a tail page of about 600 transcript items (markdown with code blocks and
 *   tables, thoughts, file edits with diff stats, subagent cards), then a live turn with a diff,
 *   a command, a subagent and a plan; three older pages above it.
 * - [PAGED_TITLE]: a regular 50-message tail and exactly three older pages, the last `exhausted`.
 * - A few short chats so the drawer looks like a real one.
 *
 * The titles are what the benchmark journeys tap (`apps/android/benchmark-journeys`).
 */
internal object BenchFixture {
    const val HOST_ID = "bench-host"
    const val HOST_NAME = "Benchmark host"
    const val PROJECT_ID = "bench-project"
    const val CWD = "/src/troupe-web"
    const val EPOCH = "bench-epoch-1"
    const val LONG_TITLE = "Benchmark: long transcript"
    const val PAGED_TITLE = "Benchmark: paged history"

    /** `get_session_payload_tail`'s default; the domain asks for it on every open. */
    private const val PAGE = 50

    /** Fixed, so relative times and orderings never depend on when the run happens. */
    const val NOW = 1_766_000_000_000L

    val agent = AgentId("bench-agent")

    val project = ProjectSummary(
        id = ProjectId(PROJECT_ID),
        name = "troupe-web",
        color = "blue",
        path = CWD,
        isArchived = false,
        isDefault = true,
    )

    val projects = ProjectList(listOf(project), defaultProjectId = project.id)

    val chats: List<BenchChat> = listOf(
        // 83 turns of four messages make the ~600-item tail; three older pages sit above it.
        BenchChat.generate("bench-long", LONG_TITLE, turns = 125, tailMessages = 332, olderPages = 3, live = true, age = 0),
        BenchChat.generate("bench-paged", PAGED_TITLE, turns = 50, tailMessages = PAGE, olderPages = 3, live = false, age = 1),
        BenchChat.generate("bench-c3", "Fix the flaky login test", turns = 6, tailMessages = PAGE, olderPages = 0, live = false, age = 2),
        BenchChat.generate("bench-c4", "Add dark mode to settings", turns = 4, tailMessages = PAGE, olderPages = 0, live = false, age = 3),
        BenchChat.generate("bench-c5", "Billing webhook retries", turns = 8, tailMessages = PAGE, olderPages = 0, live = false, age = 4),
        BenchChat.generate("bench-c6", "Upgrade the router", turns = 3, tailMessages = PAGE, olderPages = 0, live = false, age = 5),
    )

    private val byId = chats.associateBy { it.id.value }

    val index: List<PersistedSessionSummary> = chats.map { it.summary() }

    fun chat(id: SessionId): BenchChat? = byId[id.value]

    /** The newest page: at least [limit] messages, more for a chat built with a bigger tail. */
    fun tail(id: SessionId, limit: Int?): MaterializedSessionPayload? {
        val chat = chat(id) ?: return null
        val count = maxOf(limit ?: PAGE, chat.tailMessages)
        val messages = chat.messages.takeLast(count)
        return chat.page(messages, upTo = Long.MAX_VALUE, exhausted = null)
    }

    /** The page ending at [beforeSeq], anchor included, as the host pages it. */
    fun before(id: SessionId, beforeSeq: Long, limit: Int?): MaterializedSessionPayload? {
        val chat = chat(id) ?: return null
        val messages = chat.messages.filter { it.seq <= beforeSeq }.takeLast(limit ?: PAGE)
        val exhausted = messages.isEmpty() || messages.first().seq == chat.messages.first().seq
        return chat.page(messages, upTo = beforeSeq, exhausted = exhausted)
    }
}

/** One chat: its history as restored rows (messages and tool summaries) and an optional live turn. */
internal class BenchChat(
    val id: SessionId,
    val title: String,
    val messages: List<MaterializedChatMessage>,
    val tools: List<MaterializedToolCallSummary>,
    val tailMessages: Int,
    val live: List<Pair<Long, SessionEvent>>,
    private val updatedAt: Long,
) {
    val lastSeq: Long = maxOf(messages.lastOrNull()?.seq ?: 0L, tools.lastOrNull()?.seq ?: 0L)

    fun summary() = PersistedSessionSummary(
        storageKey = "bench/${id.value}",
        sessionId = id,
        stableAgentNamespace = "config:acp-registry:claude-acp",
        projectId = ProjectId(BenchFixture.PROJECT_ID),
        cwd = BenchFixture.CWD,
        title = title,
        createdAt = updatedAt - 3_600_000,
        lastActivityAt = updatedAt,
        status = PersistedSessionStatus.Active,
        messageCount = messages.size.toLong(),
        toolCount = tools.size.toLong(),
        lastSeq = live.lastOrNull()?.first ?: lastSeq,
        resumeEligible = true,
        logEpoch = BenchFixture.EPOCH,
    )

    /** A history page of [page] plus the tool summaries between its first message and [upTo]. */
    fun page(page: List<MaterializedChatMessage>, upTo: Long, exhausted: Boolean?): MaterializedSessionPayload {
        val from = page.firstOrNull()?.seq ?: Long.MAX_VALUE
        return MaterializedSessionPayload(
            metadata = SessionPayloadMetadata(
                id = id,
                messageCount = messages.size.toLong(),
                lastSeq = lastSeq,
                agentId = BenchFixture.agent,
                agentConfigId = "acp-registry:claude-acp",
                title = title,
                cwd = BenchFixture.CWD,
                projectId = BenchFixture.PROJECT_ID,
                createdAt = updatedAt - 3_600_000,
                lastActivityAt = updatedAt,
                logEpoch = BenchFixture.EPOCH,
                status = PersistedSessionStatus.Active,
                turnActive = false,
            ),
            messages = page,
            toolCalls = tools.filter { it.seq in from..upTo },
            exhausted = exhausted,
        )
    }

    companion object {
        /**
         * Builds [turns] turns, then drops the oldest messages so the history is exactly the tail
         * plus [olderPages] pages: each `_before` page repeats its anchor, so it adds `PAGE - 1`.
         */
        fun generate(
            id: String,
            title: String,
            turns: Int,
            tailMessages: Int,
            olderPages: Int,
            live: Boolean,
            age: Int,
        ): BenchChat {
            val sessionId = SessionId(id)
            val messages = ArrayList<MaterializedChatMessage>()
            val tools = ArrayList<MaterializedToolCallSummary>()
            var seq = 0L
            fun next(step: Long): Long {
                seq += step
                return seq
            }
            fun message(rowId: String, role: ChunkRole, text: String) {
                val at = next(3)
                messages += MaterializedChatMessage(
                    id = rowId.ifEmpty { "snapshot:${role.value}:$at" },
                    role = role,
                    blocks = listOf(ContentBlock.Text(text)),
                    streaming = false,
                    timestamp = BenchFixture.NOW + at * 1_000,
                    seq = at,
                )
            }
            for (turn in 0 until turns) {
                message("turn:t$turn", ChunkRole.User, BenchText.prompt(turn))
                message("", ChunkRole.Thought, BenchText.thought(turn))
                message("", ChunkRole.Agent, BenchText.intro(turn))
                repeat(2 + turn % 3) { edit ->
                    val at = next(2)
                    val path = BenchText.path(turn, edit)
                    tools += MaterializedToolCallSummary(
                        toolCallId = "$id-t$turn-edit$edit",
                        kind = ToolKind.Edit,
                        status = ToolCallStatus.Completed,
                        locations = listOf(ToolCallLocation(path)),
                        diffStat = DiffStat(added = 4L + (turn * 7 + edit * 3) % 40, removed = (turn * 5 + edit) % 17L),
                        title = "Edit ${path.substringAfterLast('/')}",
                        seq = at,
                        timestamp = BenchFixture.NOW + at * 1_000,
                        restoredSummary = true,
                    )
                }
                if (turn % 4 == 3) {
                    val at = next(2)
                    tools += MaterializedToolCallSummary(
                        toolCallId = BenchText.dispatchId(id, turn),
                        kind = ToolKind.Other,
                        status = ToolCallStatus.Completed,
                        title = BenchText.subagentTitle(turn),
                        seq = at,
                        timestamp = BenchFixture.NOW + at * 1_000,
                        meta = BenchText.subagentMeta(id, BenchText.dispatchId(id, turn), BenchText.subagentTitle(turn)),
                        restoredSummary = false,
                    )
                }
                message("", ChunkRole.Agent, BenchText.summary(turn))
            }
            val keep = tailMessages + olderPages * (PAGE_STEP)
            val firstKept = (messages.size - keep).coerceAtLeast(0)
            val kept = messages.subList(firstKept, messages.size).toList()
            val keptFrom = kept.first().seq
            val chat = BenchChat(
                id = sessionId,
                title = title,
                messages = kept,
                tools = tools.filter { it.seq >= keptFrom },
                tailMessages = tailMessages,
                live = emptyList(),
                updatedAt = BenchFixture.NOW - age * 3_600_000L,
            )
            if (!live) return chat
            return BenchChat(
                id = sessionId,
                title = title,
                messages = chat.messages,
                tools = chat.tools,
                tailMessages = tailMessages,
                live = BenchLiveTurn.events(sessionId, firstSeq = chat.lastSeq + 1),
                updatedAt = BenchFixture.NOW - age * 3_600_000L,
            )
        }

        /** What one `_before` page of 50 adds once its anchor is deduplicated. */
        private const val PAGE_STEP = 49
    }
}
