package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.PersistedSessionSummary
import dev.usetroupe.android.core.model.ProjectList
import kotlinx.serialization.Serializable

/** What a computer last listed: its chats, their projects, and what is pinned or archived. */
@Serializable
data class HostSnapshot(
    val sessions: List<PersistedSessionSummary>,
    val projects: ProjectList,
    val layout: SidebarLayout = SidebarLayout(),
)

/** Keeps each computer's [HostSnapshot] on this phone, so its chats are listed before it answers and while it is away. */
interface HostSnapshots {
    /** Null when there is none, or none this version can read. */
    suspend fun load(hostId: String): HostSnapshot?

    suspend fun save(hostId: String, snapshot: HostSnapshot)

    companion object {
        /** A running turn moves its chat in the index many times a minute; one write in this time is enough. */
        const val SAVE_EVERY_MS = 10_000L
    }
}
