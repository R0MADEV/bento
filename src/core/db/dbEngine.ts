import type { DbServer, DbKind } from './dbServer'
import type { ForeignKey } from './queryBuilders'

// Shape returned by every tabular backend command (SQL rows, EXPLAIN plans…).
export interface TableData { columns: string[]; rows: string[][] }

export const KIND_LABEL: Record<DbKind, string> = {
  mysql: 'MySQL', mariadb: 'MariaDB', mongodb: 'MongoDB', postgres: 'PostgreSQL', redis: 'Redis',
}

export const isMongo = (s: DbServer): boolean => s.kind === 'mongodb'
export const isPg = (s: DbServer): boolean => s.kind === 'postgres'
export const isRedis = (s: DbServer): boolean => s.kind === 'redis'

export const envValue = (env: string[], key: string): string =>
  env.find(e => e.startsWith(`${key}=`))?.slice(key.length + 1) ?? ''

// SQL engines share the same grid logic; only the command prefix differs.
export const sqlCmd = (s: DbServer, op: string): string => `db_docker_${isPg(s) ? 'pg' : 'mysql'}_${op}`

export const creds = (s: DbServer): { user: string; password: string } =>
  ({ user: s.user ?? '', password: s.password ?? '' })

// Where to run: a Docker container, or a local server (empty container → host:port).
export const target = (s: DbServer): { container: string; host: string; port: number } =>
  ({ container: s.container ?? '', host: s.host, port: s.port })

export const sqlEscQ = (v: string): string => v.replace(/'/g, "''")

export const parseRedisLines = (raw: string): string[] => {
  const values: string[] = []
  for (const rawLine of raw.split('\n')) {
    const line = rawLine.trim()
    if (!/^\d+\)/.test(line)) continue
    values.push(redisLineValue(line))
  }
  return values
}

// The value of one numbered `redis-cli` reply line, unquoted.
function redisLineValue(line: string): string {
  const m = line.match(/^\d+\)\s+(.*)$/)
  if (!m) return ''
  const v = m[1]
  const isQuoted = v.startsWith('"') && v.endsWith('"')
  if (!isQuoted) return v
  return v.slice(1, -1).replace(/\\"/g, '"').replace(/\\\\/g, '\\')
}

// Positions of the primary-key columns in a result (a key column it lacks is skipped).
export function primaryKeyIndexes(pk: string[], columns: string[]): number[] {
  const indexes: number[] = []
  for (const column of pk) {
    const index = columns.indexOf(column)
    if (index < 0) continue
    indexes.push(index)
  }
  return indexes
}

// Records, by column, where each foreign key leaving `table` points to.
export function addTableRelations(map: Map<string, { ref_table: string; ref_column: string }>, fks: ForeignKey[], table: string): void {
  for (const f of fks) {
    if (f.table !== table) continue
    map.set(f.column, { ref_table: f.ref_table, ref_column: f.ref_column })
  }
}
