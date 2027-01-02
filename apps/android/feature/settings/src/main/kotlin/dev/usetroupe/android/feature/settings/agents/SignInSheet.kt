package dev.usetroupe.android.feature.settings.agents

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.feature.settings.SettingsField

/** Signs an agent in on the computer: one step at a time, with the way on at the bottom. */
@Composable
fun SignInSheet(signIn: SignInUi, actions: SecretActions, onEvent: (SignInEvent) -> Unit) {
    val say = { text: String -> text.replace("{name}", signIn.agent).replace("{computer}", signIn.computer) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(SignInEvent.Close) },
        title = say(SignInCopy.TITLE),
        bodyPadding = PaddingValues(top = 4.dp, bottom = 12.dp),
        footer = { StepButtons(signIn.step, actions, onEvent) },
    ) {
        signIn.account?.let { Line(SignInCopy.FOR_ACCOUNT.replace("{name}", it), muted = true) }
        when (val step = signIn.step) {
            SignInStep.Starting -> Line(say(SignInCopy.STARTING))
            SignInStep.Waiting -> Line(say(SignInCopy.WAITING))
            is SignInStep.Choose -> {
                Line(say(SignInCopy.CHOOSE))
                step.ways.forEach { way ->
                    SheetRow(way.name, subtitle = way.detail, chevron = true, onClick = { onEvent(SignInEvent.Pick(way.id)) })
                }
            }
            is SignInStep.PasteCode -> {
                Line(SignInCopy.PASTE_CODE)
                Paste(SignInCopy.PASTE_CODE_FIELD, null, step.typed, step.sending, step.error, onEvent)
                Line(SignInCopy.OTHER_ACCOUNT, muted = true)
            }
            is SignInStep.PasteAddress -> if (step.openedThere) {
                Line(say(SignInCopy.OPENED_THERE))
            } else {
                Line(SignInCopy.PASTE_ADDRESS)
                Paste(SignInCopy.PASTE_ADDRESS_FIELD, SignInCopy.ADDRESS_HINT, step.typed, step.sending, step.error, onEvent)
            }
            is SignInStep.EnterCode -> {
                Line(if (step.opened) SignInCopy.ENTER_CODE_OPENED else if (step.code != null) SignInCopy.ENTER_CODE else step.text)
                if (step.opened && step.code == null) Line(step.text, muted = true)
                step.code?.let { DeviceCode(it) }
            }
            is SignInStep.Done -> Line(step.line)
            is SignInStep.Failed -> Line(step.line)
        }
    }
}

@Composable
private fun Line(text: String, muted: Boolean = false) = Text(
    text,
    style = TroupeTheme.typography.listSecond.copy(lineHeight = 20.sp),
    color = if (muted) TroupeTheme.colors.mutedForeground else TroupeTheme.colors.foreground,
    modifier = Modifier.padding(horizontal = 24.dp).semantics { liveRegion = LiveRegionMode.Polite },
)

@Composable
private fun Paste(label: String, hint: String?, typed: String, sending: Boolean, error: String?, onEvent: (SignInEvent) -> Unit) {
    Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, style = TroupeTheme.typography.sectionLabel, color = TroupeTheme.colors.mutedForeground)
        SettingsField(
            value = typed,
            onValueChange = { onEvent(SignInEvent.Typed(it)) },
            label = label,
            placeholder = hint,
            enabled = !sending,
            secret = true,
            onSubmit = { onEvent(SignInEvent.Send) },
        )
        if (error != null) {
            Text(
                error,
                style = TroupeTheme.typography.listSecond,
                color = TroupeTheme.colors.destructive,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
    }
}

/** The code to enter on the page, large, and spelled out for a screen reader. */
@Composable
private fun DeviceCode(code: String) = Text(
    code,
    style = TroupeTheme.typography.code.copy(fontSize = 22.sp, lineHeight = 30.sp, fontWeight = FontWeight.SemiBold, letterSpacing = 2.sp),
    color = TroupeTheme.colors.foreground,
    textAlign = TextAlign.Center,
    modifier = Modifier
        .fillMaxWidth()
        .padding(horizontal = 20.dp)
        .background(TroupeTheme.colors.muted, TroupeRadii.XlShape)
        .padding(horizontal = 12.dp, vertical = 12.dp)
        .semantics { contentDescription = code.toList().joinToString(" ") },
)

@Composable
private fun StepButtons(step: SignInStep, actions: SecretActions, onEvent: (SignInEvent) -> Unit) {
    val open = { url: String ->
        actions.open(url)
        onEvent(SignInEvent.Opened)
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        when (step) {
            SignInStep.Starting, SignInStep.Waiting, is SignInStep.Choose -> Wide(SignInCopy.CANCEL, TroupeButtonVariant.Secondary) { onEvent(SignInEvent.Close) }
            is SignInStep.PasteCode -> PasteButtons(step.url, step.typed, step.sending, canSend = true, open, actions, onEvent)
            is SignInStep.PasteAddress -> PasteButtons(step.url, step.typed, step.sending, canSend = !step.openedThere, open, actions, onEvent)
            is SignInStep.EnterCode -> {
                Wide(SignInCopy.OPEN) { open(step.url) }
                ButtonRow {
                    step.code?.let { Small(SignInCopy.COPY_CODE) { actions.copy(it) } }
                    Small(SignInCopy.COPY_LINK) { actions.copy(step.url) }
                }
            }
            is SignInStep.Done -> Wide(SignInCopy.DONE) { onEvent(SignInEvent.Close) }
            is SignInStep.Failed ->
                if (step.canRetry) Wide(SignInCopy.RETRY) { onEvent(SignInEvent.Retry) } else Wide(SignInCopy.DONE) { onEvent(SignInEvent.Close) }
        }
    }
}

/** The page comes first; once something is pasted, sending it does. */
@Composable
private fun PasteButtons(
    url: String,
    typed: String,
    sending: Boolean,
    canSend: Boolean,
    open: (String) -> Unit,
    actions: SecretActions,
    onEvent: (SignInEvent) -> Unit,
) {
    val pasted = canSend && (typed.isNotBlank() || sending)
    if (pasted) {
        TroupeButton(
            if (sending) SignInCopy.FINISHING else SignInCopy.FINISH,
            { onEvent(SignInEvent.Send) },
            Modifier.fillMaxWidth(),
            size = TroupeButtonSize.Phone,
            enabled = !sending,
        )
    }
    if (!pasted) Wide(SignInCopy.OPEN) { open(url) }
    ButtonRow {
        if (pasted) Small(SignInCopy.OPEN) { open(url) }
        Small(SignInCopy.COPY_LINK) { actions.copy(url) }
    }
}

@Composable
private fun Wide(label: String, variant: TroupeButtonVariant = TroupeButtonVariant.Primary, onClick: () -> Unit) = TroupeButton(
    label,
    onClick,
    Modifier.fillMaxWidth(),
    variant = variant,
    size = TroupeButtonSize.Phone,
    leadingIcon = TroupeIcons.ExternalLink.takeIf { label == SignInCopy.OPEN },
)

@Composable
private fun Small(label: String, onClick: () -> Unit) =
    TroupeButton(label, onClick, variant = TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
