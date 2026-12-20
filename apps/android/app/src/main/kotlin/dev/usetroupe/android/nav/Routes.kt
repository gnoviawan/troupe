package dev.usetroupe.android.nav

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.toMutableStateList
import dev.usetroupe.android.ui.Gate
import java.net.URLDecoder
import java.net.URLEncoder

/** The app's destinations. The workspace ones ([Shell], [Chat], [Launcher]) draw inside the shell. */
sealed interface Route {
    /** Saved hosts not read yet. */
    data object Loading : Route

    /** No saved host and not signed in. */
    data object SignIn : Route

    /** Signed in, nothing saved yet: Your computers, empty. */
    data object NoHosts : Route

    /** The workspace with no chat open: the new-chat launcher is the pane. */
    data object Shell : Route

    data class Chat(val chatId: String) : Route

    /** The launcher over a pane that already has a chat; null is a quick chat. */
    data class Launcher(val projectId: String?) : Route

    data object AddHost : Route

    data object ScanQr : Route

    data object PairingCode : Route

    /** The connected screen for the shown host, where every way to connect ends. */
    data object Paired : Route

    data object Settings : Route

    /** A subagent of [chatId], drawn as a chat of its own; [toolCallId] is its dispatch card. */
    data class Subagent(val chatId: String, val toolCallId: String) : Route

    /** One changed file of [chatId] full screen; [subagentId] scopes the file list to a subagent's. */
    data class Diff(val chatId: String, val path: String, val subagentId: String? = null) : Route

    val inWorkspace: Boolean get() = this == Shell || this is Chat || this is Launcher

    /** The chat this route shows or sits on: the chat screen keeps it open underneath. */
    val chatOnScreen: String?
        get() = when (this) {
            is Chat -> chatId
            is Subagent -> chatId
            is Diff -> chatId
            else -> null
        }

    companion object {
        fun root(gate: Gate): Route = when (gate) {
            Gate.Loading -> Loading
            Gate.SignIn -> SignIn
            Gate.NoHosts -> NoHosts
            Gate.Shell -> Shell
        }

        fun encode(route: Route): String = when (route) {
            Loading -> "loading"
            SignIn -> "sign-in"
            NoHosts -> "no-hosts"
            Shell -> "shell"
            is Chat -> "chat:${route.chatId}"
            is Launcher -> "launcher:${route.projectId.orEmpty()}"
            AddHost -> "add-host"
            ScanQr -> "scan-qr"
            PairingCode -> "pairing-code"
            Paired -> "paired"
            Settings -> "settings"
            is Subagent -> "subagent:${parts(route.chatId, route.toolCallId)}"
            is Diff -> "diff:${parts(route.chatId, route.path, route.subagentId.orEmpty())}"
        }

        fun decode(value: String): Route? = when {
            value == "loading" -> Loading
            value == "sign-in" -> SignIn
            value == "no-hosts" -> NoHosts
            value == "shell" -> Shell
            value.startsWith("chat:") -> value.removePrefix("chat:").takeIf { it.isNotEmpty() }?.let(::Chat)
            value.startsWith("launcher:") -> Launcher(value.removePrefix("launcher:").ifEmpty { null })
            value == "add-host" -> AddHost
            value == "scan-qr" -> ScanQr
            value == "pairing-code" -> PairingCode
            value == "paired" -> Paired
            value == "settings" -> Settings
            value.startsWith("subagent:") -> split(value.removePrefix("subagent:"), 2)?.let { (chat, call) -> Subagent(chat, call) }
            value.startsWith("diff:") -> split(value.removePrefix("diff:"), 3)?.let { (chat, path, sub) -> Diff(chat, path, sub.ifEmpty { null }) }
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
    /**
     * The stack after the gate settles on [gate]: the gate's root, keeping what sits above it. A
     * first computer (from sign-in or Your computers) lands on the connected screen.
     */
    fun forGate(stack: List<Route>, gate: Gate): List<Route> {
        val root = Route.root(gate)
        if (stack.firstOrNull() == root) return stack
        val firstComputer = gate == Gate.Shell && (stack.firstOrNull() == Route.SignIn || stack.firstOrNull() == Route.NoHosts)
        return if (firstComputer) listOf(root, Route.Paired) else listOf(root)
    }

    /** A computer was added: the connected screen over the root, however the add flow was reached. */
    fun paired(stack: List<Route>): List<Route> = stack.take(1) + Route.Paired

    /** "Add another computer" from the connected screen. */
    fun addAnother(stack: List<Route>): List<Route> = stack.take(1) + Route.AddHost

    fun push(stack: List<Route>, route: Route): List<Route> = if (stack.lastOrNull() == route) stack else stack + route

    /** Shows [chatId]: replaces a chat, its subagents and diffs, or a launcher on top, else pushes it above the root. */
    fun openChat(stack: List<Route>, chatId: String): List<Route> {
        val base = stack.dropLastWhile { it is Route.Launcher || it.chatOnScreen != null }
        return base + Route.Chat(chatId)
    }

    /** A diff replaces the diff on top (Previous and Next), so back returns to where it opened. */
    fun openDiff(stack: List<Route>, diff: Route.Diff): List<Route> =
        if (stack.lastOrNull() is Route.Diff) stack.dropLast(1) + diff else push(stack, diff)

    fun pop(stack: List<Route>): List<Route> = if (stack.size > 1) stack.dropLast(1) else stack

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
