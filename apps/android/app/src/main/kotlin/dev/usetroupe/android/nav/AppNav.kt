package dev.usetroupe.android.nav

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.SnapshotStateList
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate
import kotlinx.coroutines.flow.StateFlow

/**
 * The app's back stacks and every edit a feature makes to them: the gate's stack until the shell
 * opens, then the four tabs'. The rules themselves are pure, in [BackStack] and [TabStacks].
 *
 * An edit without a tab goes to the stack on screen; one with a tab works from wherever the user is.
 */
@Stable
internal class AppNav(
    private val outer: SnapshotStateList<Route>,
    tabs: MutableState<TabStacks>,
    restored: MutableState<Boolean>,
    place: MutableState<String?>,
    private val gate: () -> Gate,
) {
    var tabs: TabStacks by tabs
        private set

    /** The last chat was put back once: a saved stack (rotation, process death) already holds it. */
    private var restored: Boolean by restored

    /** The project the tabs belong to, saved with them. */
    private var place: String? by place

    private val inShell: Boolean get() = gate() == Gate.Shell

    /**
     * The stack on screen. Until [follow] has filled the gate's stack, the first frame is blank: the
     * shell composes a frame later instead of inside the cold start's first frame.
     */
    fun visible(gate: Gate): List<Route> = if (outer.isEmpty() || gate != Gate.Shell) outer else tabs.visible

    /** The gate settled on [gate]. [lastChat] is the chat to open on a cold start. */
    suspend fun follow(gate: Gate, lastChat: suspend () -> String?) {
        val firstComputer = BackStack.firstComputer(outer, gate)
        BackStack.replace(outer, BackStack.forGate(outer, gate))
        // Signed out or every computer removed: the next sign-in starts on Home again.
        if (gate == Gate.SignIn || gate == Gate.NoHosts) tabs = TabStacks.Initial
        // The first computer (from sign-in or Your computers) lands on the connected screen.
        if (firstComputer) tabs = TabStacks.Paired
        if (!restored && gate == Gate.Shell) {
            restored = true
            if (tabs == TabStacks.Initial) lastChat()?.let(::openChat)
        }
    }

    /** System back; false when there is nothing to go back to, which leaves the app. */
    fun back(gate: Gate): Boolean {
        if (gate == Gate.Shell) {
            tabs = tabs.back() ?: return false
        } else {
            if (outer.size <= 1) return false
            outer.removeAt(outer.lastIndex)
        }
        return true
    }

    fun edit(change: (List<Route>) -> List<Route>) {
        if (inShell) tabs = tabs.edit(change = change) else BackStack.replace(outer, change(outer))
    }

    fun push(route: Route) = edit { BackStack.push(it, route) }

    fun pop() = edit(BackStack::pop)

    fun toRoot() = edit(BackStack::toRoot)

    /** Swaps the screen on top (Previous and Next), so back leaves it. */
    fun replaceTop(route: Route) = edit { BackStack.replaceTop(it, route) }

    /** Edits [tab]'s stack without showing it. */
    fun editTab(tab: Tab, change: (List<Route>) -> List<Route>) {
        tabs = tabs.edit(tab, change)
    }

    /** Opens [route] on [tab]'s stack without showing the tab. */
    fun pushOn(tab: Tab, route: Route) = editTab(tab) { BackStack.push(it, route) }

    /** Shows [tab] with [route] on top. */
    fun openOn(tab: Tab, route: Route) {
        tabs = tabs.show(tab).edit { BackStack.push(it, route) }
    }

    /** Shows [tab] where it was left. */
    fun showTab(tab: Tab) {
        tabs = tabs.show(tab)
    }

    /** A tab tap: the tab on screen goes back to its root. */
    fun selectTab(tab: Tab) {
        tabs = tabs.select(tab)
    }

    /** Shows [tab]'s first page. */
    fun showRoot(tab: Tab) {
        tabs = tabs.show(tab).edit(change = BackStack::toRoot)
    }

    /** The app is in [next]'s project ([dev.usetroupe.android.ui.ShellViewModel.place]); null while that is not known. */
    fun startProject(next: String?) {
        if (next == null || next == place) return
        if (place != null) tabs = tabs.startProjectOver()
        place = next
    }

    fun openChat(chatId: String) {
        tabs = tabs.openChat(chatId)
    }

    /** Home is to open its composer, once: [composerOpened]. */
    var composerAsked: Boolean by mutableStateOf(false)
        private set

    /** Home with its composer open. From another tab, back returns to that tab. */
    fun openComposer() {
        tabs = tabs.compose()
        composerAsked = true
    }

    fun composerOpened() {
        composerAsked = false
    }

    /** The new chats that are on their way become their chat, or give way to Home. */
    fun settleStarts(starts: Map<String, String?>) = editTab(Tab.Chats) { BackStack.settleStarts(it, starts) }

    /** A new computer: every tab starts over on it. */
    fun startOver() {
        if (inShell) tabs = TabStacks.Initial else toRoot()
    }

    /** A computer was added: the connected screen, and every tab starts over on it. */
    fun showPaired() {
        if (inShell) tabs = TabStacks.Paired else edit(BackStack::paired)
    }
}

/** [AppNav] across rotation and process death. */
@Composable
internal fun rememberAppNav(gate: StateFlow<Gate>): AppNav {
    val outer = rememberSaveable(saver = Route.StackSaver) { mutableStateListOf<Route>() }
    val tabs = rememberSaveable(stateSaver = TabStacks.Saver) { mutableStateOf(TabStacks.Initial) }
    val restored = rememberSaveable { mutableStateOf(false) }
    val place = rememberSaveable { mutableStateOf<String?>(null) }
    return remember(outer, tabs, restored, place, gate) { AppNav(outer, tabs, restored, place) { gate.value } }
}
