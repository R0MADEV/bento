import { describe, it, expect } from 'vitest'
import { isRunning, runningCount } from '../../../src/core/docker/containers'

describe('isRunning / runningCount', () => {
  it('isRunning is true only for the running state', () => {
    expect(isRunning({ state: 'running' } as never)).toBe(true)
    expect(isRunning({ state: 'exited' } as never)).toBe(false)
  })
  it('runningCount counts running containers', () => {
    expect(runningCount([{ state: 'running' }, { state: 'exited' }, { state: 'running' }] as never)).toBe(2)
  })
})
