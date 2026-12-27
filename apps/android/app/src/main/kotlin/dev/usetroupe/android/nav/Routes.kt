package dev.usetroupe.android.nav

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.toMutableStateList
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate
import java.net.URLDecoder
import java.net.URLEncoder

/** The app's destinations. A signed-in app shows four tabs, each a back stack from its [TabRoot]. */
sealed interface Route {
    /** Saved hosts not read yet. */
    data object Loading : Route

    /** No saved host and not signed in. */
    data object SignIn : Route

    /** Signed in, nothing saved yet: Your computers, empty. */
    data object NoHosts : Route

    /** A tab's first screen: Home for Chats, the project-scoped screen for the others. */
    data class TabRoot(val tab: Tab) : Route

    /**
     * One chat. [screen] is the [screenKey] of the screen this chat took over (a new chat that got
     * its id, a chat that switched agents): it stays the same screen, so nothing on it starts again.
     */
    data class Chat(val chatId: String, val screen: String? = null) : Route

    /**
     * A new chat from Send until the host has created it, under its `ChatStart` id. [from] is the New
     * chat it was sent from, back on screen if it does not start; null is Home.
     */
    data class Starting(val startId: String, val from: Launcher?) : Route

    /** New chat on [projectId]; null is a quick chat. */
    data class Launcher(val projectId: String?) : Route

    /** Search every chat on the computer. */
    data object Search : Route

    data object AddHost : Route

    data object ScanQr : Route

    data object PairingCode : Route

    /** The connected screen for the shown host, where every way to connect ends. */
    data object Paired : Route

    data object Settings : Route

    /** Settings › Computers (mockup `b-computers`). */
    data object Computers : Route

    /** Settings › Notifications (mockup `s-notif`). */
    data object Notifications : Route

    /** A subagent of [chatId], drawn as a chat of its own; [toolCallId] is its dispatch card. */
    data class Subagent(val chatId: String, val toolCallId: String) : Route

    /** One terminal full screen, on the Terminal tab's stack. */
    data class TerminalSession(val terminalId: String) : Route

    /** The project's snapshots, on the Terminal tab's stack. */
    data object TerminalSnapshots : Route

    /** One changed file of [chatId] full screen; [subagentId] scopes the file list to a subagent's. */
    data class Diff(val chatId: String, val path: String, val subagentId: String? = null) : Route

    /** A file of the Files tab's checkout in the viewer; [line] is where a search hit or link points. */
    data class FileView(val path: String, val line: Int? = null) : Route

    data object FileSearch : Route

    /** A changed file's diff from the Changes segment; [path] is relative to the repository root. */
    data class GitDiff(val path: String, val staged: Boolean) : Route

    data object GitHistory : Route

    data class Commit(val hash: String) : Route

    data class CommitDiff(val hash: String, val path: String) : Route

    /** A PR or an issue of the GitHub tab; [kind] is the host's word (`pr`, `issue`). */
    data class GithubItem(val kind: String, val number: Long) : Route

    /** A PR's checks and its failed job's log. */
    data class GithubChecks(val number: Long) : Route

    /** A screen of the shell: the chat on screen follows it ([chatOnScreen], null for none). */
    val inWorkspace: Boolean
        get() = this is TabRoot || this is Chat || this is Starting || this is Launcher || this == Search || this is FileView ||
            this == FileSearch || this is GitDiff || this == GitHistory || this is Commit || this is CommitDiff ||
            this is GithubItem || this is GithubChecks

    /** The chat this route shows or sits on: the chat screen keeps it open underneath. */
    val chatOnScreen: String?
        get() = when (this) {
            is Chat -> chatId
            is Starting -> startId
            is Subagent -> chatId
            is Diff -> chatId
            else -> null
        }

    /** What makes this the same screen across a change of route, for NavDisplay and its saved state. */
    val screenKey: String
        get() = when (this) {
            is Chat -> screen ?: toString()
            is Starting -> startId
            else -> toString()
        }

    companion object {
        fun root(gate: Gate): Route = when (gate) {
            Gate.Loading -> Loading
            Gate.SignIn -> SignIn
            Gate.NoHosts -> NoHosts
            Gate.Shell -> TabRoot(Tab.Chats)
        }

        fun encode(route: Route): String = when (route) {
            Loading -> "loading"
            SignIn -> "sign-in"
            NoHosts -> "no-hosts"
            is TabRoot -> "tab:${route.tab.name}"
            Search -> "search"
            is Chat -> if (route.screen == null) "chat:${route.chatId}" else "chat-on:${parts(route.chatId, route.screen)}"
            is Starting -> "starting:${parts(route.startId, route.from?.let(::encode).orEmpty())}"
            is Launcher -> "launcher:${route.projectId.orEmpty()}"
            AddHost -> "add-host"
            ScanQr -> "scan-qr"
            PairingCode -> "pairing-code"
            Paired -> "paired"
            Settings -> "settings"
            Computers -> "computers"
            Notifications -> "notifications"
            is Subagent -> "subagent:${parts(route.chatId, route.toolCallId)}"
            is Diff -> "diff:${parts(route.chatId, route.path, route.subagentId.orEmpty())}"
            is FileView -> "file:${parts(route.path, route.line?.toString().orEmpty())}"
            FileSearch -> "file-search"
            is GitDiff -> "git-diff:${parts(route.path, route.staged.toString())}"
            GitHistory -> "git-history"
            is Commit -> "commit:${route.hash}"
            is CommitDiff -> "commit-diff:${parts(route.hash, route.path)}"
            is GithubItem -> "github-item:${parts(route.kind, route.number.toString())}"
            is GithubChecks -> "github-checks:${route.number}"
            is TerminalSession -> "terminal:${route.terminalId}"
            TerminalSnapshots -> "terminal-snapshots"
        }

        fun decode(value: String): Route? = when {
            value == "loading" -> Loading
            value == "sign-in" -> SignIn
            value == "no-hosts" -> NoHosts
            value.startsWith("tab:") -> Tab.entries.firstOrNull { it.name == value.removePrefix("tab:") }?.let(::TabRoot)
            value == "search" -> Search
            value.startsWith("chat:") -> value.removePrefix("chat:").takeIf { it.isNotEmpty() }?.let { Chat(it) }
            value.startsWith("chat-on:") -> split(value.removePrefix("chat-on:"), 2)?.let { (chat, screen) -> Chat(chat, screen) }
            value.startsWith("starting:") -> split(value.removePrefix("starting:"), 2)?.let { (start, from) -> Starting(start, decode(from) as? Launcher) }
            value.startsWith("launcher:") -> Launcher(value.removePrefix("launcher:").ifEmpty { null })
            value == "add-host" -> AddHost
            value == "scan-qr" -> ScanQr
            value == "pairing-code" -> PairingCode
            value == "paired" -> Paired
            value == "settings" -> Settings
            value == "computers" -> Computers
            value == "notifications" -> Notifications
            value.startsWith("subagent:") -> split(value.removePrefix("subagent:"), 2)?.let { (chat, call) -> Subagent(chat, call) }
            value == "terminal-snapshots" -> TerminalSnapshots
            value.startsWith("terminal:") -> value.removePrefix("terminal:").takeIf { it.isNotEmpty() }?.let(::TerminalSession)
            value.startsWith("diff:") -> split(value.removePrefix("diff:"), 3)?.let { (chat, path, sub) -> Diff(chat, path, sub.ifEmpty { null }) }
            value.startsWith("file:") -> split(value.removePrefix("file:"), 2)?.let { (path, line) -> FileView(path, line.toIntOrNull()) }
            value == "file-search" -> FileSearch
            value.startsWith("git-diff:") -> split(value.removePrefix("git-diff:"), 2)?.let { (path, staged) -> GitDiff(path, staged == "true") }
            value == "git-history" -> GitHistory
            value.startsWith("commit:") -> value.removePrefix("commit:").takeIf { it.isNotEmpty() }?.let(::Commit)
            value.startsWith("commit-diff:") -> split(value.removePrefix("commit-diff:"), 2)?.let { (hash, path) -> CommitDiff(hash, path) }
            value.startsWith("github-item:") -> split(value.removePrefix("github-item:"), 2)?.let { (kind, number) ->
                number.toLongOrNull()?.let { GithubItem(kind, it) }
            }
            value.startsWith("github-checks:") -> value.removePrefix("github-checks:").toLongOrNull()?.let(::GithubChecks)
            else -> null
        }

        /** Ids and paths may hold any character, so each part is URL-encoded around the `|`. */
        private fun parts(vararg values: String): String = values.joinToString("|") { URLEncoder.encode(it, "UTF-8") }

        private fun split(value: String, count: Int): List<String>? =
            value.split('|').takeIf { it.size == count }?.map { URLDecoder.decode(it, "UTF-8") }

        /** Keeps the back stack across rotation and process death (the saved-state bundle). */
        val StackSaver: Saver<SnapshotStateList<Route>, ArrayList<String>> = Saver(
            save = { stack -> ArrayList(stack.map(::encode)) },
            restore = { saved -> saved.mapNotNull(::decode).toMutableStateList() },
        )
    }
}

/** Back-stack edits, kept pure so the rules are testable without Compose. */
object BackStack {
    /** The stack after the gate settles on [gate]: the gate's root, keeping what sits above it. */
    fun forGate(stack: List<Route>, gate: Gate): List<Route> {
        val root = Route.root(gate)
        if (stack.firstOrNull() == root) return stack
        return listOf(root)
    }

    /** The gate opens the shell on a first computer (from sign-in or Your computers): show [TabStacks.Paired]. */
    fun firstComputer(stack: List<Route>, gate: Gate): Boolean =
        gate == Gate.Shell && (stack.firstOrNull() == Route.SignIn || stack.firstOrNull() == Route.NoHosts)

    /** A computer was added before the shell opened: the connected screen over the gate's root. */
    fun paired(stack: List<Route>): List<Route> = stack.take(1) + Route.Paired

    /** "Add another computer" from the connected screen. */
    fun addAnother(stack: List<Route>): List<Route> = stack.take(1) + Route.AddHost

    fun push(stack: List<Route>, route: Route): List<Route> = if (stack.lastOrNull() == route) stack else stack + route

    /** Shows [chatId]: replaces a chat, its subagents and diffs, or a launcher on top, else pushes it above the root. */
    fun openChat(stack: List<Route>, chatId: String): List<Route> = belowChat(stack) + Route.Chat(chatId)

    /** The chat on [stack] goes on as [chatId], on the same screen. */
    fun continueChat(stack: List<Route>, chatId: String): List<Route> =
        belowChat(stack) + Route.Chat(chatId, stack.lastOrNull { it is Route.Chat || it is Route.Starting }?.screenKey)

    private fun belowChat(stack: List<Route>): List<Route> = stack.dropLastWhile { it is Route.Launcher || it.chatOnScreen != null }

    /** Shows the new chat [startId] in place of the launcher it was sent from, or over Home. */
    fun openStart(stack: List<Route>, startId: String): List<Route> =
        belowChat(stack) + Route.Starting(startId, from = stack.lastOrNull() as? Route.Launcher)

    /**
     * Each [Route.Starting] whose chat exists by now ([starts], by start id) becomes that chat; one
     * that is not in [starts] did not start, and gives way to the composer it was sent from.
     */
    fun settleStarts(stack: List<Route>, starts: Map<String, String?>): List<Route> = stack.flatMapIndexed { index, route ->
        when {
            route !is Route.Starting -> listOf(route)
            route.startId !in starts -> listOfNotNull(route.from.takeIf { index == stack.lastIndex })
            else -> listOf(starts[route.startId]?.let { Route.Chat(it, route.screenKey) } ?: route)
        }
    }

    /** A diff replaces the diff on top (Previous and Next), so back returns to where it opened. */
    fun openDiff(stack: List<Route>, diff: Route.Diff): List<Route> =
        if (stack.lastOrNull() is Route.Diff) stack.dropLast(1) + diff else push(stack, diff)

    fun pop(stack: List<Route>): List<Route> = if (stack.size > 1) stack.dropLast(1) else stack

    /** Previous and Next on a diff swap the screen on top instead of stacking another. */
    fun replaceTop(stack: List<Route>, route: Route): List<Route> = if (stack.size > 1) stack.dropLast(1) + route else push(stack, route)

    fun toRoot(stack: List<Route>): List<Route> = stack.take(1)

    /**
     * Puts [next] in place of [stack]'s contents. The edits above hand back their input when
     * nothing changes, so [next] can be [stack] itself; it is copied before the stack is cleared.
     */
    fun replace(stack: MutableList<Route>, next: List<Route>) {
        val target = next.toList()
        if (target == stack.toList()) return
        stack.clear()
        stack.addAll(target)
    }
}

/**
 * The shell's four back stacks and the tab on screen. Each stack starts at its tab's [Route.TabRoot]
 * and keeps its place while another tab shows. Pure, so the rules are testable without Compose.
 */
data class TabStacks(val current: Tab, val stacks: Map<Tab, List<Route>>) {
    val visible: List<Route> get() = stacks.getValue(current)

    /** [change] applied to [tab]'s stack; the same instance when nothing changes, so recomposition skips. */
    fun edit(tab: Tab = current, change: (List<Route>) -> List<Route>): TabStacks {
        val before = stacks.getValue(tab)
        val after = change(before).ifEmpty { listOf(Route.TabRoot(tab)) }
        return if (after == before) this else copy(stacks = stacks + (tab to after))
    }

    /** A tab tap. Tapping the tab on screen goes back to its root, as Android's tab bars do. */
    fun select(tab: Tab): TabStacks = if (tab == current) edit { BackStack.toRoot(it) } else copy(current = tab)

    /** System back: pops the tab, then a tab's root goes to Chats; null on Home's root, which exits. */
    fun back(): TabStacks? = when {
        visible.size > 1 -> edit { it.dropLast(1) }
        current != Tab.Chats -> copy(current = Tab.Chats)
        else -> null
    }

    /** Shows [chatId] on the Chats tab, from wherever the user is. */
    fun openChat(chatId: String): TabStacks = copy(current = Tab.Chats).edit(Tab.Chats) { BackStack.openChat(it, chatId) }

    companion object {
        val Initial: TabStacks = TabStacks(Tab.Chats, Tab.entries.associateWith { listOf(Route.TabRoot(it)) })

        /** A computer was added: every tab starts over on it, and Chats shows the connected screen. */
        val Paired: TabStacks = Initial.edit(Tab.Chats, BackStack::paired)

        /** `<current tab>`, then each stack's routes after a `#<tab>` marker (no route encodes with `#`). */
        fun encode(nav: TabStacks): ArrayList<String> = ArrayList<String>().apply {
            add(nav.current.name)
            for (tab in Tab.entries) {
                add("#${tab.name}")
                nav.stacks.getValue(tab).forEach { add(Route.encode(it)) }
            }
        }

        fun decode(saved: List<String>): TabStacks {
            val current = Tab.entries.firstOrNull { it.name == saved.firstOrNull() } ?: return Initial
            val stacks = Initial.stacks.toMutableMap()
            var tab: Tab? = null
            val routes = mutableListOf<Route>()
            fun flush() {
                val t = tab ?: return
                if (routes.firstOrNull() == Route.TabRoot(t)) stacks[t] = routes.toList()
            }
            for (item in saved.drop(1)) {
                if (item.startsWith("#")) {
                    flush()
                    tab = Tab.entries.firstOrNull { it.name == item.removePrefix("#") }
                    routes.clear()
                } else {
                    Route.decode(item)?.let(routes::add)
                }
            }
            flush()
            return TabStacks(current, stacks)
        }

        /** Keeps the four stacks across rotation and process death. */
        val Saver: Saver<TabStacks, ArrayList<String>> = Saver(save = { encode(it) }, restore = { decode(it) })
    }
}
