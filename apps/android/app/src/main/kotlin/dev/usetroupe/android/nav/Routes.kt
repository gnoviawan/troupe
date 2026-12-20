package dev.usetroupe.android.nav

import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.snapshots.SnapshotStateList
import androidx.compose.runtime.toMutableStateList
import dev.usetroupe.android.ui.Gate

/** The app's destinations. The workspace ones ([Shell], [Chat], [Launcher]) draw inside the shell. */
sealed interface Route {
    /** Saved hosts not read yet. */
    data object Loading : Route

    /** No saved host and not signed in. */
    data object SignIn : Route

    /** Signed in, nothing saved yet: the host picker as the whole screen. */
    data object NoHosts : Route

    /** The workspace with no chat open: the new-chat launcher is the pane. */
    data object Shell : Route

    data class Chat(val chatId: String) : Route

    /** The launcher over a pane that already has a chat; null is a quick chat. */
    data class Launcher(val projectId: String?) : Route

    data object AddHost : Route

    data object ScanQr : Route

    data object PairingCode : Route

    data object ManualUrl : Route

    data object Settings : Route

    val inWorkspace: Boolean get() = this == Shell || this is Chat || this is Launcher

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
            ManualUrl -> "manual-url"
            Settings -> "settings"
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
            value == "manual-url" -> ManualUrl
            value == "settings" -> Settings
            else -> null
        }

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

    fun push(stack: List<Route>, route: Route): List<Route> = if (stack.lastOrNull() == route) stack else stack + route

    /** Shows [chatId]: replaces a chat or launcher on top, else pushes it above the root. */
    fun openChat(stack: List<Route>, chatId: String): List<Route> {
        val base = stack.dropLastWhile { it is Route.Chat || it is Route.Launcher }
        return base + Route.Chat(chatId)
    }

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
