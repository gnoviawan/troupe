package dev.usetroupe.android.feature.projects.shell

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.ChatDetail

/** What Home shows under its header, laid out by [HomeModel]. */
@Immutable
data class HomeUi(val body: HomeBody = HomeBody.Loading, val order: HomeOrder = HomeOrder())

sealed interface HomeBody {
    data object Loading : HomeBody

    /** Nothing is known of the chats on [computer], and it is not there to ask. */
    data class Away(val computer: String?) : HomeBody

    /** No chat on this computer yet. */
    data class FirstDay(val computer: String?, val hasProject: Boolean) : HomeBody

    /** There are chats, but none in what the header picked. */
    data class Empty(val title: String) : HomeBody

    /** [filter] tells one list from another: a change of it replaces the list, a change of a chat moves a row. */
    data class Inbox(val filter: ChatFilter, val groups: List<HomeGroup>) : HomeBody

    data class Projects(val groups: List<ProjectGroup>) : HomeBody

    /** [cards] wait or work, side by side. [groups] rest. */
    data class Focus(val filter: ChatFilter, val cards: List<HomeChatUi>, val groups: List<HomeGroup>) : HomeBody
}

/** A project's chats: who waits, who works, then the others with the unread ones first. */
@Immutable
data class ProjectGroup(
    /** Tells it from the others, also from one with the same name. */
    val key: String,
    val name: String,
    /** Shows only these chats. Null when the header cannot pick them: the project is archived or gone. */
    val filter: ChatFilter?,
    val chats: List<ChatRowUi>,
    /** Uncommitted lines, when there are some. */
    val changes: DiffStat? = null,
    /** A new chat can start in it. */
    val takesTasks: Boolean = false,
)

/** Home's groups, in order. Chats that rest are split by the day of their last activity. */
enum class HomeGroupKind(val label: String) {
    NeedsYou("Needs you"),
    Working("Working"),
    Today("Today"),
    Yesterday("Yesterday"),
    Earlier("Earlier"),
}

@Immutable
data class HomeGroup(
    val kind: HomeGroupKind,
    val chats: List<HomeChatUi>,
    /** Said beside the label. */
    val count: Int? = null,
)

/** One chat of the list. The one to answer next has a [card]. */
@Immutable
data class HomeChatUi(
    val row: ChatRowUi,
    val card: AskCardUi? = null,
    /** It was just answered: on its way down it passes over the others. */
    val answered: Boolean = false,
)

/** What the raised chat adds to its row. */
@Immutable
data class AskCardUi(
    val requestId: String,
    /** The command, in mono. */
    val command: String? = null,
    /** The question or the title of the request. */
    val text: String? = null,
    val button: CardButton,
    val canReject: Boolean = false,
    /** Given: the buttons make place for it. */
    val said: Said? = null,
    /** Why the answer did not count. */
    val problem: String? = null,
    /** What it asks is on its way: the card has the size it will have. */
    val coming: Boolean = false,
)

sealed interface CardButton {
    val label: String

    data class Allow(override val label: String) : CardButton

    /** Opens the chat, where all of the request is. */
    data class Open(override val label: String) : CardButton
}

/** What the card says after a tap. */
@Immutable
data class Said(val words: String, val icon: Icon) {
    enum class Icon { Allowed, Rejected, Waiting }
}

/** An answer given on Home, from the tap until the computer's own word about the chat is here. */
sealed interface HomeAnswer {
    val ask: ChatAsk

    /** Shown on the card, which stays: the computer can drop the request before it was read. */
    data class Told(override val ask: ChatAsk, val said: Said) : HomeAnswer

    /** It counted, so the chat goes on. */
    data class Settled(override val ask: ChatAsk) : HomeAnswer

    /** It did not count. [answerable] is false when another try cannot work either. */
    data class Failed(override val ask: ChatAsk, val problem: String, val answerable: Boolean = true) : HomeAnswer
}

/** What must not jump while the user reads: who is asked about first, and which working chat is where. */
@Immutable
data class HomeOrder(val lead: String? = null, val working: List<String> = emptyList())

/** Everything [HomeModel] lays out. */
@Immutable
data class HomeInput(
    val chats: List<HomeChat>,
    val projects: List<ProjectEntry>,
    val nowMs: Long,
    val filter: ChatFilter = ChatFilter.All,
    val view: HomeView = HomeView.Inbox,
    /** By project id; only projects that have some. */
    val changes: Map<String, DiffStat> = emptyMap(),
    /** [chats] is known; empty then means there are none. */
    val loaded: Boolean = true,
    val computer: String? = null,
    /** The computer is offline or lets this phone in no more: what a chat does now is not known. */
    val away: Boolean = false,
    /** This phone may answer requests. */
    val canAnswer: Boolean = true,
    /** By chat id; empty on an older computer. */
    val details: Map<String, ChatDetail> = emptyMap(),
    /** [details] were asked for and are not here yet. */
    val detailsComing: Boolean = false,
    /** By chat id. */
    val answers: Map<String, HomeAnswer> = emptyMap(),
)
