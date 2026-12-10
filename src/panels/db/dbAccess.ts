import { invoke } from '@tauri-apps/api/core'
import type { DbServer } from '../../core/db/dbServer'
import { isMongo, isPg, isRedis, sqlCmd, creds, target } from '../../core/db/dbEngine'
import type { ForeignKey } from '../../core/db/queryBuilders'

// What a grid needs to turn a read-only result into an editable one.
export interface EditMeta {
  s: DbServer
  db: string
  table: string
  pkIdx: number[]
  fkColMap: Map<string, { ref_table: string; ref_column: string }>
}

export const listDatabases = (s: DbServer): Promise<string[]> => {
  if (isRedis(s)) return invoke<string[]>('db_docker_redis_dbs', { ...target(s), password: s.password ?? '' })
  if (isMongo(s)) return invoke<string[]>('db_docker_list_mongo', { ...target(s), ...creds(s) })
  if (isPg(s)) return invoke<string[]>('db_docker_pg_databases', { ...target(s), db: s.connectDb ?? 'postgres', ...creds(s) })
  return invoke<string[]>('db_docker_list_mysql', { ...target(s), ...creds(s) })
}

export const listTables = (s: DbServer, db: string): Promise<string[]> => {
  if (isRedis(s)) return invoke<string[]>('db_docker_redis_keys', { ...target(s), db, password: s.password ?? '' })
  const cmd = isMongo(s) ? 'db_docker_mongo_collections' : sqlCmd(s, 'tables')
  return invoke<string[]>(cmd, { ...target(s), db, ...creds(s) })
}

// DB relations: FKs in SQL, heuristic references in Mongo, nothing in Redis.
export const fetchRelations = (s: DbServer, db: string): Promise<ForeignKey[]> => {
  if (isRedis(s)) return Promise.resolve([])
  const cmd = isMongo(s) ? 'db_docker_mongo_refs' : sqlCmd(s, 'fks')
  return invoke<ForeignKey[]>(cmd, { ...target(s), db, ...creds(s) }).catch(() => [] as ForeignKey[])
}

// Looked up by the core (`bento_db::columns`); a table it cannot read shows none.
export const fetchColumns = (s: DbServer, db: string, table: string): Promise<string[]> =>
  invoke<string[]>('db_columns', { kind: s.kind, ...target(s), db, table, ...creds(s) }).catch(() => [])
