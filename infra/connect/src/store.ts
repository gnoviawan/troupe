import { Database } from 'bun:sqlite'
import {
  ConnectStore,
  HostKeyConflictError,
  HostLimitExceededError,
  HostOwnershipConflictError,
  HostQuotaExceededError,
  type SqlDriver,
  type SqlParam,
  type UpsertHostInput
} from './store-core'

export {
  ConnectStore,
  HostKeyConflictError,
  HostLimitExceededError,
  HostOwnershipConflictError,
  HostQuotaExceededError,
  type SqlDriver,
  type SqlParam,
  type UpsertHostInput
}

class BunSqliteDriver implements SqlDriver {
  readonly db: Database

  constructor(filename = ':memory:') {
    this.db = new Database(filename)
    this.db.exec('PRAGMA journal_mode = WAL;')
    this.db.exec('PRAGMA foreign_keys = ON;')
  }

  execScript(sql: string): void {
    this.db.exec(sql)
  }

  run(sql: string, params: SqlParam[] = []): number {
    const res = this.db.query(sql).run(...params)
    return res.changes
  }

  get(sql: string, params: SqlParam[] = []): Record<string, unknown> | null {
    return (this.db.query(sql).get(...params) as Record<string, unknown> | null) ?? null
  }

  all(sql: string, params: SqlParam[] = []): Record<string, unknown>[] {
    return this.db.query(sql).all(...params) as Record<string, unknown>[]
  }

  transaction<T>(fn: () => T): T {
    if (this.db.inTransaction) {
      return this.db.transaction(fn)()
    }
    return this.db.transaction(fn).immediate()
  }

  close(): void {
    this.db.close()
  }
}

export class SqliteConnectStore extends ConnectStore {
  readonly db: Database

  constructor(filename = ':memory:') {
    const driver = new BunSqliteDriver(filename)
    super(driver)
    this.db = driver.db
  }
}
