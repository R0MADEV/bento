export type DbKind = 'mysql' | 'mariadb' | 'mongodb' | 'postgres' | 'redis'

export interface DbServer {
  kind: DbKind
  source: 'docker' | 'local'
  host: string
  port: number
  container?: string
  user?: string
  password?: string
  // PostgreSQL: the maintenance database to connect to when listing databases.
  connectDb?: string
}

// Engines we can connect to and list databases from (the rest are detect-only).
export const LISTABLE: DbKind[] = ['mysql', 'mariadb', 'mongodb', 'postgres', 'redis']
