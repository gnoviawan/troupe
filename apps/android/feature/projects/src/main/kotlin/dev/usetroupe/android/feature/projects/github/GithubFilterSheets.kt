package dev.usetroupe.android.feature.projects.github

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.RowDivider
import dev.usetroupe.android.core.design.RowNote
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeSpinner
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet

/**
 * The dots of the GitHub tab: the filters, each with its choices one page further, then Refresh and the
 * repository's page. A single choice goes back by itself; labels are several, so that page stays.
 */
@Composable
internal fun GithubMenuSheet(state: GithubHomeUiState, onDismiss: () -> Unit, onEvent: (GithubHomeEvent) -> Unit, startOn: GithubFilterKind? = null) {
    var page by remember { mutableStateOf(startOn) }
    TroupeMobileSheet(
        visible = true,
        onDismissRequest = onDismiss,
        title = page?.title ?: state.repo ?: "GitHub",
        path = listOfNotNull(page?.name),
        onBack = { page = null },
        bodyPadding = PaddingValues(0.dp),
        bodySpacing = 0.dp,
        // The labels come late.
        tall = { route -> route == GithubFilterKind.Label.name },
    ) { route ->
        val filters = state.filters
        val kind = GithubFilterKind.entries.firstOrNull { it.name == route }
        if (kind == null || filters == null) {
            MenuRows(
                state = state,
                onPage = {
                    page = it
                    if (it == GithubFilterKind.Label) onEvent(GithubHomeEvent.LoadLabels)
                },
                onDismiss = onDismiss,
                onEvent = onEvent,
            )
        } else {
            FilterPage(kind, filters, onEvent, onPicked = { page = null })
        }
    }
}

@Composable
private fun MenuRows(
    state: GithubHomeUiState,
    onPage: (GithubFilterKind) -> Unit,
    onDismiss: () -> Unit,
    onEvent: (GithubHomeEvent) -> Unit,
) {
    val here = state.away == null
    state.away?.let { RowNote(it) }
    state.filters?.let { filters ->
        filters.state?.let { FilterRow(GithubFilterKind.State, it, here, onPage) }
        FilterRow(GithubFilterKind.Assignee, filters.assignee, here, onPage)
        FilterRow(GithubFilterKind.Label, filters.labels, here, onPage)
        if (state.filterLine != null) {
            SheetRow(title = "Clear filters", icon = TroupeIcons.X, enabled = here, onClick = {
                onDismiss()
                onEvent(GithubHomeEvent.ClearFilters)
            })
        }
        RowDivider()
    }
    SheetRow(title = "Refresh", icon = TroupeIcons.RefreshCw, enabled = here, onClick = {
        onDismiss()
        onEvent(GithubHomeEvent.Refresh)
    })
    if (state.repo != null) {
        SheetRow(title = "Open on GitHub", icon = TroupeIcons.ExternalLink, onClick = {
            onDismiss()
            onEvent(GithubHomeEvent.OpenOnGithub)
        })
    }
}

@Composable
private fun FilterRow(kind: GithubFilterKind, filter: GithubFilterUi, enabled: Boolean, onPage: (GithubFilterKind) -> Unit) {
    SheetRow(title = kind.title, value = filter.value, chevron = true, enabled = enabled, onClick = { onPage(kind) })
}

@Composable
private fun FilterPage(kind: GithubFilterKind, filters: GithubFiltersUi, onEvent: (GithubHomeEvent) -> Unit, onPicked: () -> Unit) {
    val filter = when (kind) {
        GithubFilterKind.State -> filters.state ?: return
        GithubFilterKind.Assignee -> filters.assignee
        GithubFilterKind.Label -> filters.labels
    }
    if (filter.options.isEmpty()) {
        when {
            filter.loading -> Box(Modifier.fillMaxWidth().heightIn(min = 96.dp), contentAlignment = Alignment.Center) {
                TroupeSpinner(
                    size = 20.dp,
                    tint = TroupeTheme.colors.mutedForeground,
                    modifier = Modifier.semantics { contentDescription = "Loading labels" },
                )
            }
            else -> RowNote(filter.error ?: "This repository has no labels.")
        }
        return
    }
    filter.options.forEach { option ->
        key(option.id) {
            SheetRow(
                title = option.label,
                selected = option.selected,
                // Only the page that takes several shows a tick.
                end = if (option.selected && kind == GithubFilterKind.Label) ({ Tick() }) else null,
                onClick = {
                    if (kind == GithubFilterKind.Label) {
                        onEvent(GithubHomeEvent.ToggleLabel(option.id))
                    } else {
                        onEvent(GithubHomeEvent.Pick(kind, option.id))
                        onPicked()
                    }
                },
            )
        }
    }
}

@Composable
private fun Tick() {
    Icon(TroupeIcons.Check, contentDescription = null, tint = TroupeTheme.colors.foreground, modifier = Modifier.size(18.dp))
}
