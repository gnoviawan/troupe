package dev.usetroupe.android.nav

import androidx.compose.runtime.saveable.Saver
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.ui.Gate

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
        gate == Gate.Shell && (stack.firstOrNull() == HostsRoute.SignIn || stack.firstOrNull() == HostsRoute.NoHosts)

    /** A computer was added before the shell opened: the connected screen over the gate's root. */
    fun paired(stack: List<Route>): List<Route> = stack.take(1) + HostsRoute.Paired

    /** "Add another computer" from the connected screen. */
    fun addAnother(stack: List<Route>): List<Route> = stack.take(1) + HostsRoute.AddHost

    fun push(stack: List<Route>, route: Route): List<Route> = if (stack.lastOrNull() == route) stack else stack + route

    /** Shows [chatId]: replaces a chat, its subagents and diffs, or a launcher on top, else pushes it above the root. */
    fun openChat(stack: List<Route>, chatId: String): List<Route> = belowChat(stack) + ChatsRoute.Chat(chatId)

    /** The chat on [stack] goes on as [chatId], on the same screen. */
    fun continueChat(stack: List<Route>, chatId: String): List<Route> =
        belowChat(stack) + ChatsRoute.Chat(chatId, stack.lastOrNull { it is ChatsRoute.Chat || it is ChatsRoute.Starting }?.screenKey)

    private fun belowChat(stack: List<Route>): List<Route> = stack.dropLastWhile { it is ChatsRoute.Launcher || it.chatOnScreen != null }

    /**
     * Shows the new chat [startId] in [projectId], the project picked in the launcher, in place of the
     * launcher it was sent from, or over Home.
     */
    fun openStart(stack: List<Route>, startId: String, projectId: String? = launcherOn(stack)?.projectId): List<Route> =
        belowChat(stack) + ChatsRoute.Starting(startId, from = launcherOn(stack)?.copy(projectId = projectId))

    private fun launcherOn(stack: List<Route>): ChatsRoute.Launcher? = stack.lastOrNull() as? ChatsRoute.Launcher

    /**
     * Each [ChatsRoute.Starting] whose chat exists by now ([starts], by start id) becomes that chat; one
     * that is not in [starts] did not start, and gives way to the composer it was sent from.
     */
    fun settleStarts(stack: List<Route>, starts: Map<String, String?>): List<Route> = stack.flatMapIndexed { index, route ->
        when {
            route !is ChatsRoute.Starting -> listOf(route)
            route.startId !in starts -> listOfNotNull(route.from.takeIf { index == stack.lastIndex })
            else -> listOf(starts[route.startId]?.let { ChatsRoute.Chat(it, route.screenKey) } ?: route)
        }
    }

    /** A diff replaces the diff on top (Previous and Next), so back returns to where it opened. */
    fun openDiff(stack: List<Route>, diff: ChatsRoute.Diff): List<Route> =
        if (stack.lastOrNull() is ChatsRoute.Diff) stack.dropLast(1) + diff else push(stack, diff)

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

    /** Another project: what Terminal, Files and GitHub have open is of the one before. Chats are of every project. */
    fun startProjectOver(): TabStacks = (Tab.entries - Tab.Chats).fold(this) { all, tab -> all.edit(tab, BackStack::toRoot) }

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
