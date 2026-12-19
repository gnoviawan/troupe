package dev.usetroupe.android.bench

import dev.usetroupe.android.core.model.ChunkRole
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.Plan
import dev.usetroupe.android.core.model.PlanEntry
import dev.usetroupe.android.core.model.PlanEntryPriority
import dev.usetroupe.android.core.model.PlanEntryStatus
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.StopReason
import dev.usetroupe.android.core.model.ToolCall
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.core.model.ToolCallLocation
import dev.usetroupe.android.core.model.ToolCallStatus
import dev.usetroupe.android.core.model.ToolCallUpdate
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.core.model.TurnId
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * The turn the long chat replays on `subscribe`, after its tail page: the cards a restored page
 * never carries (a diff with its texts, command output, a running then finished subagent with its
 * own text, a plan), so the live fold runs too.
 */
internal object BenchLiveTurn {
    private const val READ_PATH = "${BenchFixture.CWD}/src/components/chat/transcript-list.tsx"
    private const val EDIT_PATH = "${BenchFixture.CWD}/src/components/chat/use-older-history.ts"

    fun events(chatId: SessionId, firstSeq: Long): List<Pair<Long, SessionEvent>> {
        val agent = BenchFixture.agent
        val turn = TurnId("live")
        val dispatch = BenchText.dispatchId(chatId.value, 999)
        val subagentTitle = "Check the scroll anchor"
        val events = listOf<SessionEvent>(
            SessionEvent.UserPrompt(
                agentId = agent,
                sessionId = chatId,
                turnId = turn,
                content = listOf(ContentBlock.Text("Keep the reading position when older rows load, then finish the plan.")),
            ),
            SessionEvent.MessageChunk(
                agentId = agent,
                sessionId = chatId,
                role = ChunkRole.Thought,
                content = ContentBlock.Text(
                    "Prepending rows shifts the first visible index. The list has to remember the key of the " +
                        "first visible row and scroll back to it after the page lands.",
                ),
                messageId = "live-thought",
            ),
            SessionEvent.ToolCallStarted(
                agentId = agent,
                sessionId = chatId,
                toolCall = ToolCall(
                    toolCallId = "live-read",
                    title = "Read transcript-list.tsx",
                    kind = ToolKind.Read,
                    status = ToolCallStatus.Completed,
                    locations = listOf(ToolCallLocation(READ_PATH)),
                    rawInput = buildJsonObject { put("file_path", READ_PATH) },
                ),
            ),
            SessionEvent.ToolCallStarted(
                agentId = agent,
                sessionId = chatId,
                toolCall = ToolCall(
                    toolCallId = "live-edit",
                    title = "Edit use-older-history.ts",
                    kind = ToolKind.Edit,
                    status = ToolCallStatus.Completed,
                    locations = listOf(ToolCallLocation(EDIT_PATH)),
                    content = listOf(ToolCallContent.Diff(EDIT_PATH, OLD_HOOK, NEW_HOOK)),
                ),
            ),
            SessionEvent.ToolCallStarted(
                agentId = agent,
                sessionId = chatId,
                toolCall = ToolCall(
                    toolCallId = "live-run",
                    title = "bun test src/components/chat",
                    kind = ToolKind.Execute,
                    status = ToolCallStatus.Completed,
                    rawInput = buildJsonObject { put("command", "bun test src/components/chat") },
                    content = listOf(ToolCallContent.Content(ContentBlock.Text(TEST_OUTPUT))),
                ),
            ),
            SessionEvent.ToolCallStarted(
                agentId = agent,
                sessionId = chatId,
                toolCall = ToolCall(
                    toolCallId = dispatch,
                    title = subagentTitle,
                    kind = ToolKind.Other,
                    status = ToolCallStatus.InProgress,
                    meta = BenchText.subagentMeta(chatId.value, dispatch, subagentTitle, activity = "working", reason = null, ended = false),
                ),
            ),
            SessionEvent.MessageChunk(
                agentId = agent,
                sessionId = chatId,
                role = ChunkRole.Agent,
                content = ContentBlock.Text("Scrolled 3 pages up and back: the anchor row stayed under the finger every time."),
                messageId = "live-sub-reply",
                parentToolCallId = dispatch,
            ),
            SessionEvent.ToolCallUpdated(
                agentId = agent,
                sessionId = chatId,
                update = ToolCallUpdate(
                    toolCallId = dispatch,
                    status = ToolCallStatus.Completed,
                    meta = BenchText.subagentMeta(chatId.value, dispatch, subagentTitle),
                ),
            ),
            SessionEvent.PlanUpdated(
                agentId = agent,
                sessionId = chatId,
                plan = Plan(
                    entries = listOf(
                        PlanEntry("Remember the first visible row before a page loads", PlanEntryPriority.High, PlanEntryStatus.Completed),
                        PlanEntry("Restore it after the rows are prepended", PlanEntryPriority.High, PlanEntryStatus.Completed),
                        PlanEntry("Cover it with a test", PlanEntryPriority.Medium, PlanEntryStatus.Completed),
                        PlanEntry("Measure the frame time while paging", PlanEntryPriority.Low, PlanEntryStatus.InProgress),
                    ),
                ),
            ),
            SessionEvent.MessageChunk(
                agentId = agent,
                sessionId = chatId,
                role = ChunkRole.Agent,
                content = ContentBlock.Text(REPLY),
                messageId = "live-reply",
            ),
            SessionEvent.PromptCompleted(
                agentId = agent,
                sessionId = chatId,
                stopReason = StopReason.EndTurn,
                turnId = turn,
            ),
        )
        return events.mapIndexed { index, event -> firstSeq + index to event }
    }

    private const val OLD_HOOK = """export function useOlderHistory(list: ListHandle, load: () => Promise<number>) {
  const [loading, setLoading] = useState(false)
  async function onTop() {
    if (loading) return
    setLoading(true)
    await load()
    setLoading(false)
  }
  return { loading, onTop }
}
"""

    private const val NEW_HOOK = """export function useOlderHistory(list: ListHandle, load: () => Promise<number>) {
  const [loading, setLoading] = useState(false)
  async function onTop() {
    if (loading) return
    setLoading(true)
    const anchor = list.firstVisibleKey()
    try {
      const added = await load()
      if (added > 0 && anchor) list.scrollToKey(anchor, { align: 'start' })
    } finally {
      setLoading(false)
    }
  }
  return { loading, onTop }
}
"""

    private const val TEST_OUTPUT = """bun test v1.3.4

src/components/chat/transcript-list.test.tsx:
(pass) keeps the anchor row when older rows load [12.40ms]
(pass) does not load twice while a page is in flight [3.10ms]
(pass) shows the start of the chat once exhausted [2.02ms]

 3 pass
 0 fail
Ran 3 tests across 1 file. [210.00ms]"""

    private const val REPLY = """### Reading position kept

The list now remembers the **first visible row** before a page loads and scrolls back to it after the rows are prepended.

| Check | Before | After |
| --- | ---: | ---: |
| Rows jumped on page load | 3 of 3 | 0 of 3 |
| Pages loaded twice | 1 | 0 |

```ts
const anchor = list.firstVisibleKey()
const added = await load()
if (added > 0 && anchor) list.scrollToKey(anchor, { align: 'start' })
```

Next: measure the frame time while paging."""
}
