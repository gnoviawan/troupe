import { Database } from 'bun:sqlite'
import {
  ConnectStore,
  HostLimitExceededError,
  type SqlDriver,
  type SqlParam,
  type UpsertHostInput
} from './store-core'

export { ConnectStore, HostLimitExceededError, type SqlDriver, type SqlParam, type UpsertHostInput }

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

  run(sql: string, params: SqlParam[] = []): void {
    this.db.query(sql).run(...params)
  }

  get(sql: string, params: SqlParam[] = []): Record<string, unknown> | null {
    return (this.db.query(sql).get(...params) as Record<string, unknown> | null) ?? null
  }

  all(sql: string, params: SqlParam[] = []): Record<string, unknown>[] {
    return this.db.query(sql).all(...params) as Record<string, unknown>[]
  }

  transaction<T>(fn: () => T): T {
    return this.db.transaction(fn)()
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
