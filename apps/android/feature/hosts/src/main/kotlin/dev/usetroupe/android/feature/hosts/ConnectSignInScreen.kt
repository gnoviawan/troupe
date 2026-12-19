package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeTheme

/**
 * The Connect sign-in gate (`components/WebTokenGateScreen.tsx`).
 *
 * Tapping sign-in hands one [ConnectSignInEvent.SignIn] to the host, which opens the GitHub
 * authorize page in a Custom Tab and polls; the screen then shows the waiting row until the host
 * reports success by moving the state out of the gate. Direct servers also take an access token,
 * exactly as the PWA's `direct` mode does.
 */
@Composable
fun ConnectSignInScreen(state: ConnectSignInUiState, onEvent: (ConnectSignInEvent) -> Unit) {
    val colors = TroupeTheme.colors
    val type = TroupeTheme.typography
    val busy = state.stage == ConnectGateStage.SigningIn || state.stage == ConnectGateStage.WaitingInBrowser
    val signInLabel = when {
        busy -> HostsCopy.SIGNING_IN
        state.mode == ConnectGateMode.Hosted -> HostsCopy.SIGN_IN_GITHUB
        else -> HostsCopy.SIGN_IN_CONNECT
    }
    val title = if (state.mode == ConnectGateMode.Hosted) {
        HostsCopy.GATE_HOSTED_TITLE
    } else {
        HostsCopy.fill(HostsCopy.GATE_DIRECT_TITLE, mapOf("name" to (state.serverName ?: "")))
    }
    val body = if (state.mode == ConnectGateMode.Hosted) HostsCopy.GATE_HOSTED_BODY else HostsCopy.GATE_DIRECT_BODY

    HostsCenteredScreen {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(20.dp)) {
            GateCard {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(title, style = type.body.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                    Text(body, style = type.caption, color = colors.mutedForeground)
                }
                GateButton(
                    text = signInLabel,
                    onClick = { onEvent(ConnectSignInEvent.SignIn) },
                    enabled = !busy,
                    busy = busy,
                )
                if (state.stage == ConnectGateStage.WaitingInBrowser) {
                    Row(
                        Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = HostsCopy.FINISH_SIGNING_IN,
                            style = type.caption,
                            color = colors.mutedForeground,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            TroupeButton(
                                text = HostsCopy.CONTINUE_TO_GITHUB,
                                onClick = { onEvent(ConnectSignInEvent.ContinueToGithub) },
                                variant = TroupeButtonVariant.Secondary,
                                size = TroupeButtonSize.Sm,
                            )
                            TroupeButton(
                                text = HostsCopy.CANCEL,
                                onClick = { onEvent(ConnectSignInEvent.CancelSignIn) },
                                variant = TroupeButtonVariant.Ghost,
                                size = TroupeButtonSize.Sm,
                            )
                        }
                    }
                }
                if (state.mode == ConnectGateMode.Hosted && state.error != null) {
                    Text(state.error, style = type.caption, color = colors.destructive)
                }
            }

            if (state.mode == ConnectGateMode.Direct) {
                OrDivider()

                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                    Column(
                        Modifier.fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = HostsCopy.TOKEN_TITLE,
                            style = type.dialogTitle.copy(lineHeight = 28.sp),
                            color = colors.foreground,
                            textAlign = TextAlign.Center,
                        )
                        Text(
                            text = HostsCopy.TOKEN_BODY,
                            style = type.body,
                            color = colors.mutedForeground,
                            textAlign = TextAlign.Center,
                        )
                    }
                    HostsTextField(
                        value = state.token,
                        onValueChange = { onEvent(ConnectSignInEvent.TokenChange(it)) },
                        label = HostsCopy.TOKEN_LABEL,
                        placeholder = HostsCopy.TOKEN_PLACEHOLDER,
                        password = true,
                        keyboardType = KeyboardType.Password,
                        imeAction = ImeAction.Go,
                        enabled = state.stage != ConnectGateStage.SubmittingToken,
                        onSubmit = { onEvent(ConnectSignInEvent.SubmitToken) },
                    )
                    if (state.error != null) FormError(state.error)
                    GateButton(
                        text = if (state.stage == ConnectGateStage.SubmittingToken) HostsCopy.VERIFYING else HostsCopy.CONTINUE,
                        onClick = { onEvent(ConnectSignInEvent.SubmitToken) },
                        variant = TroupeButtonVariant.Secondary,
                        enabled = state.stage != ConnectGateStage.SubmittingToken,
                        busy = state.stage == ConnectGateStage.SubmittingToken,
                    )
                }
            }
        }
    }
}
