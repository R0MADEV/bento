// @vitest-environment happy-dom
import { describe, expect, it, vi, beforeEach } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => undefined as unknown),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { fetchColumns, listDatabases, listTables, fetchRelations } from '../../../src/panels/db/dbAccess'
import type { DbServer } from '../../../src/core/db/dbServer'

function server(over: Partial<DbServer> = {}): DbServer {
  return { kind: 'mysql', source: 'docker', host: '127.0.0.1', port: 3306, container: 'db1', ...over }
}

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.invoke.mockResolvedValue(undefined)
})

describe('listDatabases', () => {
  it('picks the command for each engine', async () => {
    mocks.invoke.mockResolvedValue([])
    await listDatabases(server({ kind: 'redis', password: 'pw' }))
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_redis_dbs', expect.objectContaining({ password: 'pw' }))

    await listDatabases(server({ kind: 'mongodb' }))
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_list_mongo', expect.anything())

    await listDatabases(server({ kind: 'mysql' }))
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_list_mysql', expect.anything())
  })

  it('connects Postgres through its maintenance database', async () => {
    mocks.invoke.mockResolvedValue([])
    await listDatabases(server({ kind: 'postgres' }))
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_pg_databases', expect.objectContaining({ db: 'postgres' }))

    await listDatabases(server({ kind: 'postgres', connectDb: 'app' }))
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_pg_databases', expect.objectContaining({ db: 'app' }))
  })
})

describe('listTables', () => {
  it('lists keys, collections or tables depending on the engine', async () => {
    mocks.invoke.mockResolvedValue([])
    await listTables(server({ kind: 'redis' }), '0')
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_redis_keys', expect.objectContaining({ db: '0' }))

    await listTables(server({ kind: 'mongodb' }), 'app')
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_mongo_collections', expect.anything())

    await listTables(server({ kind: 'postgres' }), 'app')
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_pg_tables', expect.anything())
  })
})

describe('fetchRelations', () => {
  it('has no relations for Redis and never calls the backend', async () => {
    expect(await fetchRelations(server({ kind: 'redis' }), '0')).toEqual([])
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('uses the heuristic reference command for Mongo and the FK one for SQL', async () => {
    mocks.invoke.mockResolvedValue([])
    await fetchRelations(server({ kind: 'mongodb' }), 'app')
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_mongo_refs', expect.anything())

    await fetchRelations(server({ kind: 'mysql' }), 'app')
    expect(mocks.invoke).toHaveBeenLastCalledWith('db_docker_mysql_fks', expect.anything())
  })

  it('degrades to no relations when the backend fails', async () => {
    mocks.invoke.mockRejectedValue(new Error('no permission'))
    expect(await fetchRelations(server({ kind: 'mysql' }), 'app')).toEqual([])
  })
})

describe('fetchColumns', () => {
  // Looked up by the core (`bento_db::columns`), which knows how each engine is escaped.
  it('asks the core for them, whatever the engine', async () => {
    mocks.invoke.mockResolvedValue(['id (integer)'])
    expect(await fetchColumns(server({ kind: 'postgres', user: 'u', password: 'pw' }), 'app', 'sales.orders')).toEqual(['id (integer)'])
    expect(mocks.invoke).toHaveBeenCalledWith('db_columns', {
      kind: 'postgres', container: 'db1', host: '127.0.0.1', port: 3306, db: 'app', table: 'sales.orders', user: 'u', password: 'pw',
    })
  })

  it('returns no columns instead of throwing when the query fails', async () => {
    mocks.invoke.mockRejectedValue(new Error('denied'))
    expect(await fetchColumns(server({ kind: 'mysql' }), 'app', 'orders')).toEqual([])
  })
})
