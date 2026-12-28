package dev.usetroupe.android.session

import android.content.Context
import dev.usetroupe.android.core.data.domain.HostSnapshot
import dev.usetroupe.android.core.data.domain.HostSnapshots
import dev.usetroupe.android.core.model.TroupeJson
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException

/** [HostSnapshots] as one JSON file for each computer, in [folder]. A file it cannot read is as good as none. */
class HostSnapshotFiles(private val folder: File, private val io: CoroutineContext = Dispatchers.IO) : HostSnapshots {
    private val files = Mutex()

    override suspend fun load(hostId: String): HostSnapshot? = work {
        val file = file(hostId).takeIf { it.exists() } ?: return@work null
        try {
            TroupeJson.decodeFromString(HostSnapshot.serializer(), file.readText())
        } catch (_: SerializationException) {
            null
        }
    }

    override suspend fun save(hostId: String, snapshot: HostSnapshot) {
        work {
            folder.mkdirs()
            // Whole or not at all: the app can be killed while it writes.
            val next = File(folder, "${name(hostId)}.new")
            next.writeText(TroupeJson.encodeToString(HostSnapshot.serializer(), snapshot))
            next.renameTo(file(hostId))
        }
    }

    /** Forgets the computers that were removed from this phone. */
    suspend fun keepOnly(hostIds: Collection<String>) {
        work {
            val kept = hostIds.mapTo(HashSet()) { file(it).name }
            folder.listFiles().orEmpty().filterNot { it.name in kept }.forEach(File::delete)
        }
    }

    private suspend fun <T> work(block: () -> T?): T? = withContext(io) {
        files.withLock {
            try {
                block()
            } catch (_: IOException) {
                null
            }
        }
    }

    private fun file(hostId: String) = File(folder, "${name(hostId)}.json")

    /** A host id comes from outside and can hold any character. */
    private fun name(hostId: String): String =
        MessageDigest.getInstance("SHA-256").digest(hostId.toByteArray()).joinToString("") { "%02x".format(it) }

    companion object {
        /** Out of the phone's backup, like the cached chats. */
        fun create(context: Context): HostSnapshotFiles = HostSnapshotFiles(File(context.noBackupFilesDir, "host_lists"))
    }
}
