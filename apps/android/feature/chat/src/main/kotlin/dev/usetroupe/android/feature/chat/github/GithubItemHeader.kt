package dev.usetroupe.android.feature.chat.github

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeHairline
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.files.GitText
import dev.usetroupe.android.feature.chat.files.cardSegment

/** `.g-hd`: the solid pill and byline, the title, the refs, then labels and assignees. */
@Composable
internal fun ItemHeader(header: GithubHeaderUi, refs: Pair<String, String>?) {
    val colors = TroupeTheme.colors
    Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            StatePill(header.pill)
            Text(
                text = header.byline,
                style = GitText.meta,
                color = colors.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        Text(
            text = header.title,
            style = GithubItemText.title,
            color = colors.foreground,
            modifier = Modifier.padding(top = 10.dp, bottom = 8.dp).semantics { heading() },
        )
        if (refs != null) RefsRow(head = refs.first, base = refs.second)
        if (header.labels.isNotEmpty() || header.assignees.isNotEmpty()) {
            LabelsAndAssignees(labels = header.labels, assignees = header.assignees)
        } else {
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** The one solid status pill, as on github.com (docs/design/status.md "GitHub items"). */
@Composable
private fun StatePill(pill: GithubPillUi) {
    val colors = TroupeTheme.colors
    val look = pill.glyph.look(colors)
    Row(
        Modifier
            .heightIn(min = 28.dp)
            .background(look.fill, RoundedCornerShape(14.dp))
            .padding(start = 10.dp, end = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(look.icon, contentDescription = null, tint = look.onFill, modifier = Modifier.size(15.dp))
        Text(text = pill.label, style = GithubItemText.pill, color = look.onFill, maxLines = 1)
    }
}

/** `.g-br`: `fix-login → main` in mono refs. */
@Composable
private fun RefsRow(head: String, base: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.semantics(mergeDescendants = true) { contentDescription = "Merges $head into $base" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Ref(head, Modifier.weight(1f, fill = false))
        Icon(TroupeIcons.ArrowRight, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(14.dp))
        Ref(base, Modifier.weight(1f, fill = false))
    }
}

@Composable
private fun Ref(name: String, modifier: Modifier = Modifier) {
    val colors = TroupeTheme.colors
    Box(
        modifier
            .heightIn(min = 24.dp)
            .background(colors.muted, RoundedCornerShape(7.dp))
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(text = name, style = GithubItemText.ref, color = colors.secondaryForeground, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** `.g-meta`: the tag glyph and label badges, then the people glyph and assignee initials. No chevron: nothing edits them here. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LabelsAndAssignees(labels: List<String>, assignees: List<String>) {
    val colors = TroupeTheme.colors
    val words = buildList {
        if (labels.isNotEmpty()) add("Labels: ${labels.joinToString(", ")}")
        if (assignees.isNotEmpty()) add("Assignees: ${assignees.joinToString(", ")}")
    }.joinToString(". ")
    FlowRow(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 44.dp)
            .padding(vertical = 11.dp)
            .clearAndSetSemantics { contentDescription = words },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (labels.isNotEmpty()) {
            MetaGlyph(TroupeIcons.Tag)
            labels.forEach { LabelBadge(it) }
        }
        if (assignees.isNotEmpty()) {
            if (labels.isNotEmpty()) Spacer(Modifier.width(2.dp))
            MetaGlyph(TroupeIcons.User)
            assignees.forEach { Initials(it, size = 22.dp) }
        }
    }
    Spacer(Modifier.height(4.dp))
}

@Composable
private fun MetaGlyph(icon: ImageVector) {
    Box(Modifier.height(22.dp), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = TroupeTheme.colors.mutedForeground, modifier = Modifier.size(15.dp))
    }
}

/** `.g-lbl`: a neutral label badge. */
@Composable
private fun LabelBadge(text: String) {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(7.dp)
    Box(
        Modifier
            .heightIn(min = 22.dp)
            .background(colors.secondary, shape)
            .border(TroupeHairline.Thin, colors.popoverEdge, shape)
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(text = text, style = GitText.pill, color = colors.secondaryForeground, maxLines = 1)
    }
}

/** Initials in a circle: 22dp for assignees, 28dp beside a comment. */
@Composable
internal fun Initials(text: String, size: Dp) {
    val colors = TroupeTheme.colors
    Box(
        Modifier
            .size(size)
            .background(colors.secondary, TroupeRadii.Full)
            .border(TroupeHairline.Thin, colors.popoverEdge, TroupeRadii.Full),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            style = if (size > 24.dp) GithubItemText.avatar else GithubItemText.avatarSmall,
            color = colors.secondaryForeground,
            maxLines = 1,
        )
    }
}

/** One `.list` card holding [content]'s rows. */
@Composable
internal fun CardRows(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .padding(horizontal = 12.dp)
            .fillMaxWidth()
            .cardSegment(),
        content = content,
    )
}
