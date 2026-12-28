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

    /** Shows [chatId]: replaces a chat with its subagents and diffs on top, else pushes it above the root. */
    fun openChat(stack: List<Route>, chatId: String): List<Route> = belowChat(stack) + ChatsRoute.Chat(chatId)

    /** The chat on [stack] goes on as [chatId], on the same screen. */
    fun continueChat(stack: List<Route>, chatId: String): List<Route> =
        belowChat(stack) + ChatsRoute.Chat(chatId, stack.lastOrNull { it is ChatsRoute.Chat || it is ChatsRoute.Starting }?.screenKey)

    private fun belowChat(stack: List<Route>): List<Route> = stack.dropLastWhile { it.chatOnScreen != null }

    /** Shows the new chat [startId] over Home. */
    fun openStart(stack: List<Route>, startId: String): List<Route> = belowChat(stack) + ChatsRoute.Starting(startId)

    /**
     * Each [ChatsRoute.Starting] whose chat exists by now ([starts], by start id) becomes that chat; one
     * that is not in [starts] did not start, and gives way to Home, whose composer has its message.
     */
    fun settleStarts(stack: List<Route>, starts: Map<String, String?>): List<Route> = stack.mapNotNull { route ->
        when {
            route !is ChatsRoute.Starting -> route
            route.startId !in starts -> null
            else -> starts[route.startId]?.let { ChatsRoute.Chat(it, route.screenKey) } ?: route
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
data class TabStacks(
    val current: Tab,
    val stacks: Map<Tab, List<Route>>,
    /** The tab that sent the reader to Home to start a chat ([compose]): back on Home goes there. */
    val returnTo: Tab? = null,
) {
    val visible: List<Route> get() = stacks.getValue(current)

    /** [change] applied to [tab]'s stack; the same instance when nothing changes, so recomposition skips. */
    fun edit(tab: Tab = current, change: (List<Route>) -> List<Route>): TabStacks {
        val before = stacks.getValue(tab)
        val after = change(before).ifEmpty { listOf(Route.TabRoot(tab)) }
        if (after == before) return this
        // Once the reader goes on from Home, back is Home's again.
        return copy(stacks = stacks + (tab to after), returnTo = returnTo.takeIf { tab != Tab.Chats })
    }

    /** Shows [tab] where it was left. */
    fun show(tab: Tab): TabStacks = copy(current = tab, returnTo = null)

    /** A tab tap. Tapping the tab on screen goes back to its root, as Android's tab bars do. */
    fun select(tab: Tab): TabStacks = if (tab == current) edit { BackStack.toRoot(it) } else show(tab)

    /** Another project: what Terminal, Files and GitHub have open is of the one before. Chats are of every project. */
    fun startProjectOver(): TabStacks = (Tab.entries - Tab.Chats).fold(this) { all, tab -> all.edit(tab, BackStack::toRoot) }

    /** Home, to write a new chat's first message; back returns to the tab this was asked on. */
    fun compose(): TabStacks {
        val from = if (current == Tab.Chats) returnTo else current
        return show(Tab.Chats).edit(change = BackStack::toRoot).copy(returnTo = from)
    }

    /** What back has to do on this tab's root; false on Home's, unless another tab sent the reader there. */
    val rootGoesBack: Boolean get() = current != Tab.Chats || returnTo != null

    /** System back: pops the tab, then a tab's root goes to Chats, and Home to [returnTo]; null when it leaves the app. */
    fun back(): TabStacks? = when {
        visible.size > 1 -> edit { it.dropLast(1) }
        current != Tab.Chats -> show(Tab.Chats)
        else -> returnTo?.let(::show)
    }

    /** Shows [chatId] on the Chats tab, from wherever the user is. */
    fun openChat(chatId: String): TabStacks = show(Tab.Chats).edit { BackStack.openChat(it, chatId) }

    companion object {
        val Initial: TabStacks = TabStacks(Tab.Chats, Tab.entries.associateWith { listOf(Route.TabRoot(it)) })

        /** A computer was added: every tab starts over on it, and Chats shows the connected screen. */
        val Paired: TabStacks = Initial.edit(Tab.Chats, BackStack::paired)

        /** `<current tab>`, with `<` and [returnTo] when there is one, then each stack's routes after a `#<tab>` marker (no route encodes with `#`). */
        fun encode(nav: TabStacks): ArrayList<String> = ArrayList<String>().apply {
            add(nav.current.name + nav.returnTo?.let { "<${it.name}" }.orEmpty())
            for (tab in Tab.entries) {
                add("#${tab.name}")
                nav.stacks.getValue(tab).forEach { add(Route.encode(it)) }
            }
        }

        fun decode(saved: List<String>): TabStacks {
            val shown = saved.firstOrNull().orEmpty().split('<').map { name -> Tab.entries.firstOrNull { it.name == name } }
            val current = shown.first() ?: return Initial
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
            return TabStacks(current, stacks, returnTo = shown.getOrNull(1))
        }

        /** Keeps the four stacks across rotation and process death. */
        val Saver: Saver<TabStacks, ArrayList<String>> = Saver(save = { encode(it) }, restore = { decode(it) })
    }
}
