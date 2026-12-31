package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.PAGE_HEADER
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeLayout
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.pressFill

/** The link to the shown computer, as the header says it. [Connecting] is the first time since the app started. */
enum class ScopeLink { Online, Connecting, Reconnecting, Offline, NeedsYou, NotAllowed }

/** What a [ScopeHeader] says: the choice the page shows, and the computer it comes from. */
@Immutable
data class ScopeUi(
    /** "All chats", "Quick chats" or a project. */
    val title: String,
    val computer: String? = null,
    val link: ScopeLink = ScopeLink.Online,
    /** When the computer went away: "14:02", "yesterday" or "12 Dec". Null while it is not known. */
    val since: String? = null,
    /** The project's branch. A tab may say more: `scope.copy(branch = "main, 1 ahead")`. */
    val branch: String? = null,
) {
    /** What follows the computer's name; empty while it is there. */
    internal val linkWords: String
        get() = when {
            computer == null -> ""
            link == ScopeLink.Connecting -> ", connecting"
            link == ScopeLink.Reconnecting -> ", reconnecting"
            link == ScopeLink.Offline && since != null -> ", offline since $since"
            link == ScopeLink.Offline -> " is offline"
            link == ScopeLink.NeedsYou -> " needs you"
            link == ScopeLink.NotAllowed -> ", remote access is off"
            else -> ""
        }

    internal val branchWords: String get() = branch?.let { " \u00B7 $it" }.orEmpty()

    internal val label: String
        get() = buildString {
            append(title).append(". ")
            append(computer ?: NO_COMPUTER).append(linkWords)
            branch?.let { append(", branch ").append(it) }
            append(". Change")
        }

    internal companion object {
        const val NO_COMPUTER = "No computer"
    }
}

/** The header of [tab]. Chats shows the filter; the other tabs always show the active project. */
fun ShellUiState.scope(tab: Tab): ScopeUi {
    val shown = if (tab == Tab.Chats) {
        (filter as? ChatFilter.Project)?.let { picked -> projects.firstOrNull { it.id == picked.id } }
    } else {
        project
    }
    return ScopeUi(
        title = when {
            shown != null -> shown.name
            tab != Tab.Chats -> HomeChat.NO_PROJECT
            filter == ChatFilter.Quick -> ShellTitles.QUICK_CHATS
            else -> ShellTitles.ALL_CHATS
        },
        computer = host?.name,
        link = link.state,
        since = link.since,
        branch = branch.takeIf { shown?.isCurrent == true },
    )
}

/**
 * The top of every tab's first page: what it shows, with the computer and the branch under it. The
 * whole of it is one button that opens the choice ([onOpen]); [actions] are the tab's own, one or
 * two [dev.usetroupe.android.core.design.HeaderAction]. It is also the one place that says the link
 * is not there. The caller pads the status bar.
 */
@Composable
fun ScopeHeader(scope: ScopeUi, onOpen: () -> Unit, modifier: Modifier = Modifier, actions: @Composable RowScope.() -> Unit = {}) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val largeText = LocalDensity.current.fontScale >= LARGE_TEXT
    // From the first drop on, so that the return is read out too.
    var dropped by remember { mutableStateOf(false) }
    if (scope.link == ScopeLink.Reconnecting || scope.link == ScopeLink.Offline) dropped = true
    Row(
        modifier.testTag(PAGE_HEADER).fillMaxWidth().heightIn(min = TroupeLayout.PageHeaderTwoLines).padding(start = TroupeLayout.TextEdge - PRESS_INSET, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            Modifier
                .weight(1f)
                .clip(PressShape)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onOpen)
                .pressFill()
                .semantics {
                    contentDescription = scope.label
                    heading()
                    if (dropped) liveRegion = LiveRegionMode.Polite
                }
                .heightIn(min = 52.dp)
                .padding(horizontal = PRESS_INSET),
            verticalArrangement = Arrangement.Center,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = scope.title,
                    style = type.pageTitle,
                    color = colors.foreground,
                    maxLines = if (largeText) 2 else 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Icon(TroupeIcons.ChevronDown, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(18.dp))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (scope.computer != null) {
                    val line = with(LocalDensity.current) { type.meta.lineHeight.toDp() }
                    Box(Modifier.height(line), contentAlignment = Alignment.Center) { ScopeLamp(scope.link) }
                }
                if (largeText) ScopeLines(scope) else ScopeLine(scope)
            }
        }
        actions()
    }
}

/** 7dp: `connection` while the computer is there, muted while it is away, a spinner while the app tries to reach it. */
@Composable
internal fun ScopeLamp(link: ScopeLink) {
    val colors = TroupeTheme.colors
    if (link == ScopeLink.Connecting || link == ScopeLink.Reconnecting) {
        // It turns round the place of the dot, so the name after it stays.
        Box(Modifier.size(7.dp).wrapContentSize(unbounded = true)) { TroupeSpinner(size = 9.dp, tint = colors.warning) }
        return
    }
    val fill = when (link) {
        ScopeLink.Online -> colors.connection
        ScopeLink.NeedsYou -> colors.warning
        else -> colors.mutedForeground.copy(alpha = 0.55f)
    }
    Box(Modifier.size(7.dp).background(fill, TroupeRadii.Full))
}

/**
 * The computer, what its link says, and the branch, on one line. A long name and a long branch are
 * cut, each to its half of the room; the words of the link never are, since nothing else says them.
 */
@Composable
private fun ScopeLine(scope: ScopeUi) {
    @Composable
    fun Part(text: String) = Text(
        text = text,
        style = TroupeTheme.typography.meta,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Ellipsis,
    )
    Layout(
        content = {
            Part(scope.computer ?: ScopeUi.NO_COMPUTER)
            Part(scope.linkWords)
            Part(scope.branchWords)
        },
    ) { (name, words, branch), constraints ->
        fun room(width: Int) = Constraints(maxWidth = width.coerceAtLeast(0), maxHeight = constraints.maxHeight)
        val said = words.measure(room(constraints.maxWidth))
        val free = constraints.maxWidth - said.width
        val who = name.measure(room(free - minOf(branch.maxIntrinsicWidth(constraints.maxHeight), free / 2)))
        val where = branch.measure(room(free - who.width))
        val row = listOf(who, said, where)
        layout(row.sumOf { it.width }, row.maxOf { it.height }) {
            var x = 0
            row.forEach {
                it.placeRelative(x, 0)
                x += it.width
            }
        }
    }
}

/**
 * The same for large text, where one line has no room for all of it: the name on a line of its own,
 * then the words of the link and the branch over at most two. What does not fit is cut from the end,
 * so a long name or branch never costs the words. The second line has its room before it says
 * something: the link drops and the branch comes while the page is read.
 */
@Composable
private fun ScopeLines(scope: ScopeUi) = Column {
    @Composable
    fun Line(text: String, maxLines: Int) = Text(
        text = text,
        style = TroupeTheme.typography.meta,
        color = TroupeTheme.colors.mutedForeground,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
    Line(scope.computer ?: ScopeUi.NO_COMPUTER, maxLines = 1)
    val rest = (scope.linkWords + scope.branchWords).trimStart(',', ' ', '\u00B7')
    if (rest.isNotEmpty() || scope.computer != null) Line(rest, maxLines = 2)
}

/** The press fill starts this much before the text, which stays on the text edge. */
private val PRESS_INSET = 8.dp
private val PressShape = RoundedCornerShape(TroupeRadii.Sheet)
private const val LARGE_TEXT = 1.5f
