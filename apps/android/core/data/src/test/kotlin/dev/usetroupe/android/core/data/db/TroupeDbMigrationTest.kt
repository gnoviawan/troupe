package dev.usetroupe.android.core.data.db

import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * The shipped v1 schema, built by Room from the same entity classes [TroupeDb] v1 declared.
 * No DAOs: their generated implementations already exist in the main source set.
 */
@Database(
    entities = [
        HostEntity::class,
        HostCredentialEntity::class,
        ChatCacheEntity::class,
        TranscriptCacheEntity::class,
    ],
    version = 1,
    exportSchema = false,
)
abstract class TroupeDbV1 : RoomDatabase()

/**
 * v1 -> v2: the v1 rows survive untouched and the session tables work afterwards. Room checks
 * every table against the v2 entities after [TroupeMigrations.MIGRATION_1_2] runs, so a migration
 * statement that drifts from the entity fails the open.
 */
@RunWith(RobolectricTestRunner::class)
class TroupeDbMigrationTest {
    private val context = RuntimeEnvironment.getApplication()
    private val name = "troupe-migration-test.db"

    @Before
    fun setUp() {
        context.deleteDatabase(name)
    }

    @After
    fun tearDown() {
        context.deleteDatabase(name)
    }

    @Test
    fun v1RowsSurviveAndTheSessionTablesExistAfterTheMigration() = runBlocking {
        val v1 = Room.databaseBuilder(context, TroupeDbV1::class.java, name).allowMainThreadQueries().build()
        v1.openHelper.writableDatabase.apply {
            execSQL(
                "INSERT INTO hosts (host_id, name, routes_json, public_spki, fingerprint, e2ee_only, " +
                    "last_route_by_network, added_at, last_seen_at, archived) " +
                    "VALUES ('host-a', 'Studio', '[]', 'spki-a', 'fp-a', 0, '{\"net-1\":\"http://10.0.0.1\"}', 1, 2, 0)",
            )
            execSQL(
                "INSERT INTO chats_cache (host_id, session_id, project_id, title, agent_id, updated_at, last_seq, " +
                    "epoch, unread, status) VALUES ('host-a', 'sess-1', NULL, 'Fix login', NULL, 3, 7, 'e1', 0, 'idle')",
            )
            assertEquals(1, version)
        }
        v1.close()

        val v2 = Room.databaseBuilder(context, TroupeDb::class.java, name)
            .addMigrations(*TroupeMigrations.ALL)
            .allowMainThreadQueries()
            .build()
        try {
            assertEquals(TroupeDb.VERSION, v2.openHelper.readableDatabase.version)
            val host = checkNotNull(v2.hostDao().find("host-a"))
            assertEquals("Studio", host.name)
            assertEquals("{\"net-1\":\"http://10.0.0.1\"}", host.lastRouteByNetwork)
            assertEquals(7L, v2.chatCacheDao().find("host-a", "sess-1")?.lastSeq)

            v2.sessionCursorDao().upsert(SessionCursorEntity("host-a", "sess-1", "e1", 9, 10))
            v2.commandJournalDao().upsert(
                CommandJournalEntity("host-a", "turn-1", "send_prompt", "{}", "sess-1", 11),
            )
            assertEquals(9L, v2.sessionCursorDao().find("host-a", "sess-1")?.lastSeq)
            assertEquals(listOf("turn-1"), v2.commandJournalDao().forHost("host-a").map { it.commandId })

            // The new tables cascade with their host like the v1 ones.
            v2.hostDao().delete("host-a")
            assertEquals(emptyList<SessionCursorEntity>(), v2.sessionCursorDao().forHost("host-a"))
            assertEquals(emptyList<CommandJournalEntity>(), v2.commandJournalDao().forHost("host-a"))
        } finally {
            v2.close()
        }
    }
}
