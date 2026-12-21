package dev.usetroupe.android.feature.projects.github

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.PaperMonoFamily
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ShellText
import dev.usetroupe.android.feature.projects.shell.shellCard

/**
 * `.g-si`: why the tab cannot list yet, in the host's words. Signed out adds the numbered steps and
 * the login command with Copy. Check again is the one primary button.
 */
@Composable
internal fun SetupCard(card: GithubSetupUi, onEvent: (GithubHomeEvent) -> Unit) {
    val colors = TroupeTheme.colors
    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(bottom = 16.dp),
    ) {
        Column(
            Modifier
                .padding(start = 12.dp, end = 12.dp, top = 4.dp)
                .fillMaxWidth()
                .shellCard(RoundedCornerShape(18.dp))
                .padding(start = 18.dp, end = 18.dp, top = 20.dp, bottom = 18.dp),
        ) {
            Box(
                Modifier
                    .padding(bottom = 14.dp)
                    .size(44.dp)
                    .shellCard(RoundedCornerShape(12.dp), colors.secondary),
                contentAlignment = Alignment.Center,
            ) {
                Icon(TroupeIcons.Github, contentDescription = null, tint = colors.foreground, modifier = Modifier.size(24.dp))
            }
            Text(
                text = card.title,
                style = GithubText.cardTitle,
                color = colors.foreground,
                modifier = Modifier.padding(bottom = 6.dp).semantics { heading() },
            )
            Text(text = card.body, style = ShellText.body, color = colors.secondaryForeground)
            if (card.steps.isNotEmpty()) {
                Column(Modifier.padding(top = 14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    card.steps.forEachIndexed { index, step -> SetupStep(number = index + 1, text = step) }
                }
            }
            card.command?.let { command ->
                CommandBox(command = command, copied = card.copied, onCopy = { onEvent(GithubHomeEvent.CopyCommand(command)) })
            }
            CheckAgainButton(
                checking = card.checking,
                onClick = { onEvent(GithubHomeEvent.CheckAgain) },
                modifier = Modifier.padding(top = 16.dp).fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun SetupStep(number: Int, text: String) {
    val colors = TroupeTheme.colors
    val code = SpanStyle(fontFamily = PaperMonoFamily, fontSize = 12.5.sp, background = colors.muted)
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier
                .size(22.dp)
                .background(colors.muted, RoundedCornerShape(7.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Text(text = number.toString(), style = GithubText.stepNumber, color = colors.mutedForeground, maxLines = 1)
        }
        Text(text = inlineCode(text, code), style = GithubText.step, color = colors.secondaryForeground, modifier = Modifier.weight(1f))
    }
}

/** Backtick-quoted runs drawn as inline code. */
private fun inlineCode(text: String, code: SpanStyle): AnnotatedString = buildAnnotatedString {
    text.split('`').forEachIndexed { index, part ->
        if (index % 2 == 1) withStyle(code) { append(part) } else append(part)
    }
}

/** `.g-cmd`: the login command in mono on a `muted` well, with Copy. */
@Composable
private fun CommandBox(command: String, copied: Boolean, onCopy: () -> Unit) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .padding(top = 14.dp)
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .background(colors.muted, RoundedCornerShape(12.dp))
            .padding(start = 14.dp, end = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = command,
            style = GithubText.command,
            color = colors.secondaryForeground,
            modifier = Modifier.weight(1f).padding(vertical = 10.dp),
        )
        TroupeIconButton(
            icon = if (copied) TroupeIcons.Check else TroupeIcons.Copy,
            contentDescription = if (copied) "Command copied" else "Copy command",
            onClick = onCopy,
            tint = colors.secondaryForeground,
        )
    }
}

@Composable
private fun CheckAgainButton(checking: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    TroupeButton(onClick = onClick, modifier = modifier, enabled = !checking) {
        if (checking) {
            TroupeSpinner(size = 16.dp, tint = LocalContentColor.current)
        } else {
            Icon(TroupeIcons.RefreshCw, contentDescription = null, tint = LocalContentColor.current, modifier = Modifier.size(16.dp))
        }
        Text(
            text = if (checking) "Checking…" else "Check again",
            style = LocalTextStyle.current,
            color = LocalContentColor.current,
            maxLines = 1,
        )
    }
}
