package dev.usetroupe.android.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeButton
import dev.usetroupe.android.core.design.TroupeButtonSize
import dev.usetroupe.android.core.design.TroupeButtonVariant
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

@Composable
internal fun ReportBugSheet(report: BugReportUi, onEvent: (SettingsEvent) -> Unit) {
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = { onEvent(SettingsEvent.CloseBugReport) },
        title = SettingsCopy.BUG_TITLE,
        bodyPadding = FormSheetPadding,
        footer = { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) { ReportButtons(report, onEvent) } },
    ) {
        val colors = TroupeTheme.colors
        when (val stage = report.stage) {
            is BugReportStage.Filed -> Outcome(SettingsCopy.BUG_FILED, SettingsCopy.BUG_FILED_DETAIL)
            is BugReportStage.CopiedInstead ->
                Outcome(SettingsCopy.BUG_COPIED, stage.reason?.let { "${SettingsCopy.BUG_COPIED_DETAIL} ($it)" } ?: SettingsCopy.BUG_COPIED_DETAIL)
            BugReportStage.Editing, BugReportStage.Sending -> {
                val editing = stage == BugReportStage.Editing
                Text(SettingsCopy.BUG_TITLE_FIELD, style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                SettingsField(
                    value = report.title,
                    onValueChange = { onEvent(SettingsEvent.BugTitleChange(it)) },
                    label = SettingsCopy.BUG_TITLE_FIELD,
                    placeholder = SettingsCopy.BUG_TITLE_HINT,
                    enabled = editing,
                )
                Text(SettingsCopy.BUG_DESCRIPTION_FIELD, style = TroupeTheme.typography.caption.copy(fontWeight = FontWeight.Medium), color = colors.foreground)
                SettingsField(
                    value = report.description,
                    onValueChange = { onEvent(SettingsEvent.BugDescriptionChange(it)) },
                    label = SettingsCopy.BUG_DESCRIPTION_FIELD,
                    placeholder = SettingsCopy.BUG_DESCRIPTION_HINT,
                    enabled = editing,
                    singleLine = false,
                )
                Text(
                    SettingsCopy.BUG_NOTE,
                    style = TroupeTheme.typography.caption,
                    color = colors.mutedForeground,
                    modifier = Modifier.padding(bottom = 12.dp),
                )
            }
        }
    }
}

@Composable
private fun ReportButtons(report: BugReportUi, onEvent: (SettingsEvent) -> Unit) {
    when (report.stage) {
        is BugReportStage.Filed -> {
            TroupeButton(
                text = SettingsCopy.BUG_OPEN_ISSUE,
                onClick = { onEvent(SettingsEvent.OpenFiledIssue) },
                size = TroupeButtonSize.Phone,
                leadingIcon = TroupeIcons.ExternalLink,
                modifier = Modifier.fillMaxWidth(),
            )
            TroupeButton(
                text = SettingsCopy.DONE,
                onClick = { onEvent(SettingsEvent.CloseBugReport) },
                size = TroupeButtonSize.Phone,
                variant = TroupeButtonVariant.Ghost,
                modifier = Modifier.fillMaxWidth(),
            )
        }
        is BugReportStage.CopiedInstead -> TroupeButton(
            text = SettingsCopy.DONE,
            onClick = { onEvent(SettingsEvent.CloseBugReport) },
            size = TroupeButtonSize.Phone,
            variant = TroupeButtonVariant.Secondary,
            modifier = Modifier.fillMaxWidth(),
        )
        BugReportStage.Editing, BugReportStage.Sending -> {
            val sending = report.stage == BugReportStage.Sending
            report.error?.let { Text(it, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.destructive) }
            TroupeButton(
                text = if (sending) SettingsCopy.BUG_SENDING else SettingsCopy.BUG_SEND,
                onClick = { onEvent(SettingsEvent.SubmitBugReport) },
                size = TroupeButtonSize.Phone,
                enabled = !sending,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun Outcome(title: String, detail: String) {
    Column(Modifier.padding(horizontal = 4.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(title, style = TroupeTheme.typography.sheetRowTitle.copy(fontWeight = FontWeight.Medium), color = TroupeTheme.colors.foreground)
        Text(detail, style = TroupeTheme.typography.caption, color = TroupeTheme.colors.mutedForeground)
    }
}
