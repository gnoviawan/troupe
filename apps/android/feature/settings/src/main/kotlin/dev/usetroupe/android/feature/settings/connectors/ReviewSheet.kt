package dev.usetroupe.android.feature.settings.connectors

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.data.connectors.InstallFact
import dev.usetroupe.android.core.design.ButtonRow
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.sheet.ReviewFact
import dev.usetroupe.android.core.design.sheet.ReviewWarning
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.visible

/** The one step before anything is saved: what runs or where it connects, who can use it and what it can do. */
@Composable
internal fun ReviewSheet(review: ReviewUi, onApprove: () -> Unit, onDismiss: () -> Unit, onBack: (() -> Unit)? = null) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { if (!review.saving) onDismiss() },
        title = visible(review.title),
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        footer = {
            ButtonRow {
                TroupeButton(
                    if (review.saving) "Saving…" else review.approve,
                    onApprove,
                    enabled = !review.saving,
                    size = TroupeButtonSize.Phone,
                    modifier = Modifier.testTag("connector-approve"),
                )
                TroupeButton(
                    if (onBack == null) ConnectorsCopy.CANCEL else ConnectorsCopy.BACK,
                    onBack ?: onDismiss,
                    enabled = !review.saving,
                    variant = TroupeButtonVariant.Secondary,
                    size = TroupeButtonSize.Phone,
                )
            }
        },
    ) {
        review.problem?.let { ReviewWarning(visible(it), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, danger = true) }
        if (review.warnFirst) Warnings(review)
        review.facts.forEach { Fact(it) }
        if (!review.warnFirst) Warnings(review)
    }
}

/** A key in an address is under dots until somebody taps the line. */
@Composable
private fun Fact(fact: InstallFact) {
    val whole = visible(fact.value)
    val covered = if (fact.value.startsWith("http")) keyCovered(whole) else whole
    var open by remember(whole) { mutableStateOf(false) }
    if (open || covered == whole) {
        ReviewFact(fact.label, whole, code = fact.code)
    } else {
        ReviewFact("${fact.label}. ${ConnectorsCopy.TAP_FOR_ALL}", covered, Modifier.clickable(role = Role.Button) { open = true }, code = fact.code)
    }
}

@Composable
private fun Warnings(review: ReviewUi) = review.warnings.forEach { ReviewWarning(visible(it.text), danger = it.danger) }
