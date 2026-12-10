import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { errorLines } from '../../../src/core/docker/logFilter'

// Which log lines are errors is the core's (`bento_docker::log_filter`), for
// the desktop and the CLI alike.
describe('errorLines', () => {
  beforeEach(() => { invoke.mockReset() })

  it('asks the core which lines are errors', async () => {
    invoke.mockResolvedValue(['[ERROR] boom'])
    expect(await errorLines('GET / 200\n[ERROR] boom')).toEqual(['[ERROR] boom'])
    expect(invoke).toHaveBeenCalledWith('docker_error_lines', { text: 'GET / 200\n[ERROR] boom' })
  })

  it('hides nothing when the core cannot answer', async () => {
    invoke.mockRejectedValue(new Error('down'))
    expect(await errorLines('a\nb')).toEqual(['a', 'b'])
  })
})
