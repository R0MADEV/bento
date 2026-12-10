import { expect } from 'vitest'

// The SQL is built by Rust (`bento_db::query`, with its own tests): these
// doubles only return something recognisable so we can check that the panel
// asks for the right statement and sends the one it gets back as is.
export const SQL_BUILD_COMMANDS = [
  'db_sql_example',
  'db_sql_relations',
  'db_sql_join',
  'db_sql_insert',
  'db_sql_set_null',
  'db_sql_prepare',
]

export const builtSql = (cmd: string): string => `SQL(${cmd})`

export interface FakeDbSqlOptions {
  /** What `db_sql_join` returns: `null` mimics tables with no relation between them. */
  join?: string | null
}

/** The double of a `db_sql_*` command, or `undefined` if it is not one. */
export function fakeDbSql(
  cmd: string,
  args?: Record<string, unknown>,
  options: FakeDbSqlOptions = {},
): unknown | undefined {
  if (!SQL_BUILD_COMMANDS.includes(cmd)) return undefined
  if (cmd === 'db_sql_join') return options.join === undefined ? builtSql(cmd) : options.join
  if (cmd !== 'db_sql_prepare') return builtSql(cmd)
  const sql = String(args?.sql ?? '')
  const base = sql.trim().replace(/;\s*$/, '')
  return {
    sql: `PREPARED ${base}`,
    base,
    // Only the case that changes what the panel does needs telling apart:
    // without its own LIMIT, it offers pagination.
    limited: /^(select|with)\b/i.test(base) && !/\blimit\b\s+\d/i.test(base),
  }
}

/** Checks that that statement was requested with those arguments. */
export function expectSqlBuilt(
  invoke: { mock: { calls: unknown[][] } },
  cmd: string,
  args: Record<string, unknown>,
): void {
  const calls = invoke.mock.calls.filter(([name]) => name === cmd).map(([, sent]) => sent)
  expect(calls, `no se pidió ${cmd}`).not.toHaveLength(0)
  expect(calls).toContainEqual(expect.objectContaining(args))
}
