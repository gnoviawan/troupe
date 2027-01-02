package dev.usetroupe.android.core.data.db

import androidx.room.migration.Migration
import androidx.sqlite.db.SupportSQLiteDatabase

/** Schema migrations for [TroupeDb]. Every version bump adds one here and to [ALL]. */
object TroupeMigrations {
    /**
     * v1 -> v2: adds `session_cursors` and `command_journal` for the host session manager. The
     * v1 tables are untouched. The statements are the ones Room generates for
     * [SessionCursorEntity] and [CommandJournalEntity], so the post-migration schema check passes.
     */
    val MIGRATION_1_2: Migration =
        object : Migration(1, 2) {
            override fun migrate(db: SupportSQLiteDatabase) {
                db.execSQL(
                    "CREATE TABLE IF NOT EXISTS `session_cursors` (" +
                        "`host_id` TEXT NOT NULL, `session_id` TEXT NOT NULL, `log_epoch` TEXT, " +
                        "`last_seq` INTEGER NOT NULL, `updated_at` INTEGER NOT NULL, " +
                        "PRIMARY KEY(`host_id`, `session_id`), " +
                        "FOREIGN KEY(`host_id`) REFERENCES `hosts`(`host_id`) " +
                        "ON UPDATE NO ACTION ON DELETE CASCADE )"
                )
                db.execSQL(
                    "CREATE TABLE IF NOT EXISTS `command_journal` (" +
                        "`host_id` TEXT NOT NULL, `command_id` TEXT NOT NULL, `type` TEXT NOT NULL, " +
                        "`payload_json` TEXT NOT NULL, `session_id` TEXT, `created_at` INTEGER NOT NULL, " +
                        "PRIMARY KEY(`host_id`, `command_id`), " +
                        "FOREIGN KEY(`host_id`) REFERENCES `hosts`(`host_id`) " +
                        "ON UPDATE NO ACTION ON DELETE CASCADE )"
                )
            }
        }

    val ALL: Array<Migration> = arrayOf(MIGRATION_1_2)
}
