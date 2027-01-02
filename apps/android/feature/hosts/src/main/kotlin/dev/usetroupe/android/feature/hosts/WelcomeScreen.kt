package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.largeText

/**
 * Welcome (a-welcome): what Troupe is, how a phone finds its computers, and one primary
 * "Continue with GitHub". While the browser is open the primary turns into one waiting row in place.
 */
@Composable
fun WelcomeScreen(state: ConnectSignInUiState, onEvent: (ConnectSignInEvent) -> Unit) {
    ConnectScaffold(
        title = ConnectCopy.TROUPE,
        actions = {
            // Its words wrap at a large text size, so the title keeps its room.
            TroupeButton(ConnectCopy.OWN_SERVER, { onEvent(ConnectSignInEvent.OwnServer) }, Modifier.widthIn(max = 180.dp), variant = TroupeButtonVariant.Ghost, size = TroupeButtonSize.Phone)
        },
        footer = { WelcomeFooter(state, onEvent) },
    ) {
        Spacer(Modifier.weight(1f))
        Spacer(Modifier.height(24.dp))
        TroupeMarkIcon(size = 56.dp)
        Spacer(Modifier.height(28.dp))
        ConnectHeading(ConnectCopy.WELCOME_HERO, TitleSize.Hero)
        Spacer(Modifier.height(10.dp))
        ConnectBody(ConnectCopy.WELCOME_BODY)
        Spacer(Modifier.height(32.dp))
        ConnectLabel(ConnectCopy.HOW_IT_WORKS, Modifier.padding(bottom = 12.dp), heading = true)
        StepList(ConnectCopy.HOW_IT_WORKS_STEPS)
        Spacer(Modifier.weight(1f))
        Spacer(Modifier.height(16.dp))
    }
}

@Composable
private fun WaitingButtons(onEvent: (ConnectSignInEvent) -> Unit) {
    TroupeButton(ConnectCopy.REOPEN, { onEvent(ConnectSignInEvent.ContinueToGithub) }, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
    TroupeButton(ConnectCopy.CANCEL, { onEvent(ConnectSignInEvent.CancelSignIn) }, variant = TroupeButtonVariant.Ghost, size = TroupeButtonSize.Phone)
}

@Composable
private fun WelcomeFooter(state: ConnectSignInUiState, onEvent: (ConnectSignInEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    if (state.error != null) {
        Text(
            text = state.error,
            style = type.body,
            color = colors.destructive,
            modifier = Modifier.padding(horizontal = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
    if (state.error == null && state.stage == ConnectGateStage.WaitingInBrowser) {
        val under = largeText()
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(start = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TroupeSpinner(size = 16.dp)
            Text(
                text = ConnectCopy.WAITING_FOR_GITHUB,
                style = type.body,
                color = colors.mutedForeground,
                modifier = Modifier.weight(1f),
            )
            if (!under) WaitingButtons(onEvent)
        }
        if (under) ButtonRow { WaitingButtons(onEvent) }
    } else {
        val busy = state.error == null && state.stage == ConnectGateStage.SigningIn
        GateButton(
            text = if (state.error != null) ConnectCopy.TRY_AGAIN else ConnectCopy.CONTINUE_WITH_GITHUB,
            onClick = { onEvent(ConnectSignInEvent.SignIn) },
            enabled = !busy,
            busy = busy,
            leadingIcon = if (busy) null else TroupeIcons.Github,
        )
    }
    GateButton(
        text = ConnectCopy.PAIR_INSTEAD,
        onClick = { onEvent(ConnectSignInEvent.PairInstead) },
        variant = TroupeButtonVariant.Secondary,
        leadingIcon = TroupeIcons.Hash,
    )
    Text(
        text = ConnectCopy.PRIVACY,
        style = type.caption.copy(lineHeight = type.sheetRowSubtitle.lineHeight),
        color = colors.mutedForeground,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 6.dp),
    )
}
