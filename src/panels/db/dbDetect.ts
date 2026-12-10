import { invoke } from '@tauri-apps/api/core'
import type { DbServer } from '../../core/db/dbServer'

// Which servers there are, in Docker and on this machine, and how to enter
// each one: the core's rule (`bento_db::detect`).
export const detectServers = (): Promise<DbServer[]> =>
  invoke<DbServer[]>('db_servers').catch(() => [])

interface Access { user: string; password: string; connectDb: string | null }

export const resolveCreds = async (s: DbServer): Promise<void> => {
  const access = await invoke<Access>('db_access', { kind: s.kind, container: s.container ?? '' })
  s.user = access.user
  s.password = access.password
  s.connectDb = access.connectDb ?? undefined
}
