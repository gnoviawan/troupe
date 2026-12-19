package dev.usetroupe.spike.compose

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.usetroupe.spike.shared.LaunchMarker
import dev.usetroupe.spike.shared.ProjectRow
import dev.usetroupe.spike.shared.Speaker
import dev.usetroupe.spike.shared.SpikeStore
import dev.usetroupe.spike.shared.TranscriptMessage

@Composable
fun SpikeApp(initialProject: String?) {
    val store = remember { SpikeStore() }
    var open by remember { mutableStateOf(initialProject) }
    MaterialTheme(colorScheme = lightColorScheme()) {
        when (val id = open) {
            null -> ProjectListScreen(store, onOpen = { open = it })
            else -> TranscriptScreen(store, id, onBack = { open = null })
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ProjectListScreen(store: SpikeStore, onOpen: (String) -> Unit) {
    val rows by store.projects.collectAsState()
    val behavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    Scaffold(
        modifier = Modifier.nestedScroll(behavior.nestedScrollConnection),
        topBar = { LargeTopAppBar(title = { Text("Projects") }, scrollBehavior = behavior) },
    ) { padding ->
        LazyColumn(contentPadding = padding) {
            items(rows, key = { it.id }) { row ->
                ProjectItem(row, onClick = { onOpen(row.id) })
                HorizontalDivider()
            }
        }
    }
    if (rows.isNotEmpty()) {
        LaunchedEffect(Unit) {
            // The next frame callback runs after the frame that drew the rows.
            withFrameNanos { }
            LaunchMarker.firstFrame("B")
        }
    }
}

@Composable
private fun ProjectItem(row: ProjectRow, onClick: () -> Unit) {
    ListItem(
        modifier = Modifier.clickable(onClick = onClick),
        leadingContent = { Box(Modifier.size(12.dp).clip(CircleShape).background(tint(row.color))) },
        headlineContent = { Text(row.name) },
        supportingContent = { Text(row.path, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        trailingContent = { Text(if (row.isDefault) "default · ${row.chats}" else "${row.chats}") },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TranscriptScreen(store: SpikeStore, projectId: String, onBack: () -> Unit) {
    val transcript by remember(projectId) { store.transcript(projectId) }.collectAsState()
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(transcript.title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = { TextButton(onClick = onBack) { Text("‹ ${transcript.projectName}") } },
            )
        },
    ) { padding ->
        LazyColumn(
            contentPadding = PaddingValues(
                start = 16.dp,
                end = 16.dp,
                top = padding.calculateTopPadding() + 8.dp,
                bottom = padding.calculateBottomPadding() + 24.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            items(transcript.messages, key = { it.id }) { MessageItem(it) }
        }
    }
}

@Composable
private fun MessageItem(message: TranscriptMessage) {
    when (message.speaker) {
        Speaker.User -> Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            Text(
                message.text,
                modifier = Modifier
                    .widthIn(max = 300.dp)
                    .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(18.dp))
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        Speaker.Agent -> Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopStart) {
            MarkdownBlocks(message.blocks)
        }
    }
}

internal fun tint(token: String): Color = when (token) {
    "blue" -> Color(0xFF3B82F6)
    "purple" -> Color(0xFF8B5CF6)
    "green" -> Color(0xFF22C55E)
    "yellow" -> Color(0xFFEAB308)
    "red" -> Color(0xFFEF4444)
    "cyan" -> Color(0xFF06B6D4)
    "pink" -> Color(0xFFEC4899)
    "orange" -> Color(0xFFF97316)
    else -> Color(0xFF9CA3AF)
}
