package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.TroupeTouch
import dev.usetroupe.android.core.design.keycap
import dev.usetroupe.android.core.design.oneSizeFor

/** Each tab's glyph, shared by the tab bar and the stub tabs' empty states. */
internal val Tab.icon: ImageVector
    get() = when (this) {
        Tab.Chats -> TroupeIcons.Chat
        Tab.Terminal -> TroupeIcons.TerminalSquare
        Tab.Files -> TroupeIcons.Folder
        Tab.GitHub -> TroupeIcons.Github
    }

/** What TalkBack says for a tab: `Chats, 2 need you` when chats wait on the user. */
internal fun tabLabel(tab: Tab, attentionCount: Int): String = when {
    tab != Tab.Chats || attentionCount <= 0 -> tab.label
    attentionCount == 1 -> "${tab.label}, 1 needs you"
    else -> "${tab.label}, $attentionCount need you"
}

/**
 * The bottom tab bar (`.tabbar`): Chats, Terminal, Files and GitHub. The current tab's icon sits
 * on the neutral keycap pill; Chats carries the warning count of chats that need the user.
 */
@Composable
fun TroupeTabBar(
    current: Tab,
    attentionCount: Int,
    onSelect: (Tab) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = TroupeTheme.colors
    BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .background(colors.background)
            .navigationBarsPadding()
            .padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = 4.dp),
    ) {
        val size = oneSizeFor(LABELS, ShellText.tab, maxWidth / Tab.entries.size - 4.dp)
        Row {
            Tab.entries.forEach { tab ->
                TabItem(
                    tab = tab,
                    selected = tab == current,
                    count = if (tab == Tab.Chats) attentionCount else 0,
                    words = ShellText.tab.copy(fontSize = size),
                    onClick = { onSelect(tab) },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

private val LABELS = Tab.entries.map { AnnotatedString(it.label) }

@Composable
private fun TabItem(tab: Tab, selected: Boolean, count: Int, words: TextStyle, onClick: () -> Unit, modifier: Modifier) {
    val colors = TroupeTheme.colors
    val pill = RoundedCornerShape(15.dp)
    val label = tabLabel(tab, count)
    Column(
        modifier
            .heightIn(min = TroupeTouch.Target)
            .clickable(interactionSource = null, indication = null, role = Role.Tab, onClick = onClick)
            .semantics {
                contentDescription = label
                this.selected = selected
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Box(Modifier.height(30.dp), contentAlignment = Alignment.Center) {
            Box(
                Modifier
                    .size(width = 56.dp, height = 30.dp)
                    .then(if (selected) Modifier.keycap(pill).border(TroupeHairline.Thin, colors.popoverEdge, pill) else Modifier),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    tab.icon,
                    contentDescription = null,
                    tint = if (selected) colors.foreground else colors.mutedForeground,
                    modifier = Modifier.size(21.dp),
                )
            }
            if (count > 0) {
                CountBadge(
                    count = count,
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        // Large text makes it higher than the pill. The label stays where the others are.
                        .wrapContentHeight(Alignment.Top, unbounded = true)
                        .offset(x = 16.dp, y = (-4).dp),
                )
            }
        }
        Text(
            text = tab.label,
            style = words,
            color = if (selected) colors.foreground else colors.mutedForeground,
            maxLines = 1,
        )
    }
}

/** The warning count on Chats, ringed in the bar's background so it reads over the pill. */
@Composable
internal fun CountBadge(count: Int, modifier: Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .background(colors.background, TroupeRadii.Full)
            .padding(2.dp)
            .heightIn(min = 16.dp)
            .widthIn(min = 16.dp)
            .background(colors.warning, TroupeRadii.Full)
            .padding(horizontal = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = if (count > 99) "99+" else count.toString(),
            style = ShellText.badge,
            color = colors.warningForeground,
            maxLines = 1,
        )
    }
}
