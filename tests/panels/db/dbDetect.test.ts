// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => undefined as unknown),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { detectServers, resolveCreds } from '../../../src/panels/db/dbDetect'
import type { DbServer } from '../../../src/core/db/dbServer'

// Which servers there are and how to enter them is the core's to say
// (`bento_db::detect`), tested there.
const postgres = (): DbServer => ({ kind: 'postgres', source: 'docker', host: '127.0.0.1', port: 55432, container: 'pg1' })

beforeEach(() => { mocks.invoke.mockReset() })

describe('detectServers', () => {
  it('lists the servers the core finds', async () => {
    mocks.invoke.mockResolvedValue([postgres()])
    expect(await detectServers()).toEqual([postgres()])
    expect(mocks.invoke).toHaveBeenCalledWith('db_servers')
  })

  it('reports nothing instead of throwing when they cannot be looked for', async () => {
    mocks.invoke.mockRejectedValue(new Error('nope'))
    expect(await detectServers()).toEqual([])
  })
})

describe('resolveCreds', () => {
  it("fills a server with the core's way in", async () => {
    mocks.invoke.mockResolvedValue({ user: 'app', password: 'pw', connectDb: 'appdb' })
    const s = postgres()
    await resolveCreds(s)
    expect(mocks.invoke).toHaveBeenCalledWith('db_access', { kind: 'postgres', container: 'pg1' })
    expect(s).toMatchObject({ user: 'app', password: 'pw', connectDb: 'appdb' })
  })

  it('leaves the database to the default when the engine has none to connect to', async () => {
    mocks.invoke.mockResolvedValue({ user: 'root', password: '', connectDb: null })
    const s: DbServer = { kind: 'mysql', source: 'local', host: '127.0.0.1', port: 3306, container: '' }
    await resolveCreds(s)
    expect(mocks.invoke).toHaveBeenCalledWith('db_access', { kind: 'mysql', container: '' })
    expect(s.connectDb).toBeUndefined()
  })
})
