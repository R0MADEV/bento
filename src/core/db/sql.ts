import { invoke } from '@tauri-apps/api/core'
import type { DbServer } from './dbServer'
import type { ForeignKey } from './queryBuilders'

// Building SQL lives in Rust (`bento_db::query`), shared with whoever
// needs it later: quoting a name or escaping a literal is the last thing
// you want written twice, once per language.

export interface PreparedQuery {
  /** The final statement, already with the prefix or quoting the engine needs. */
  sql: string
  /** The query without a trailing semicolon, to paginate from it. */
  base: string
  /** Whether Bento added the LIMIT: then "load more" can be offered. */
  limited: boolean
}

export const exampleQuery = (s: DbServer, name: string): Promise<string> =>
  invoke<string>('db_sql_example', { kind: s.kind, name })

export const relationQuery = (s: DbServer, table: string, foreignKeys: ForeignKey[]): Promise<string> =>
  invoke<string>('db_sql_relations', { kind: s.kind, table, foreignKeys })

/** `null` when those tables aren't connected by their relations. */
export const joinQuery = (s: DbServer, tables: string[], relations: ForeignKey[]): Promise<string | null> =>
  invoke<string | null>('db_sql_join', { kind: s.kind, tables, relations })

export const insertStatement = (
  s: DbServer, db: string, table: string, values: Array<[string, string | null]>,
): Promise<string> => invoke<string>('db_sql_insert', { kind: s.kind, db, table, values })

export const setNullStatement = (
  s: DbServer, db: string, table: string, column: string, wheres: Array<[string, string]>,
): Promise<string> => invoke<string>('db_sql_set_null', { kind: s.kind, db, table, column, wheres })

/** Gives the SELECT its safety LIMIT and adapts it to the engine. */
export const prepareQuery = (s: DbServer, sql: string, names: string[]): Promise<PreparedQuery> =>
  invoke<PreparedQuery>('db_sql_prepare', { kind: s.kind, sql, names })
