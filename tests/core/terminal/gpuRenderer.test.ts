import { describe, it, expect } from 'vitest'
import { gpuAction, MAX_GPU_TERMINALS } from '../../../src/core/terminal/gpuRenderer'

const owner = { visible: true, allowed: true, lost: false, attached: false, owner: true }

describe('gpuAction', () => {
  it('paints the terminal last worked in with the GPU while it is on screen', () => {
    expect(gpuAction(owner)).toBe('attach')
  })

  it('keeps every other terminal on the DOM: one GPU atlas, not one per terminal', () => {
    expect(gpuAction({ ...owner, owner: false })).toBe('none')
    expect(gpuAction({ ...owner, owner: false, attached: true })).toBe('detach')
  })

  it('gives the GPU back when the terminal is hidden', () => {
    expect(gpuAction({ ...owner, visible: false, attached: true })).toBe('detach')
  })

  it('keeps a terminal as it is when nothing changed', () => {
    expect(gpuAction({ ...owner, attached: true })).toBe('none')
    expect(gpuAction({ ...owner, visible: false })).toBe('none')
  })

  it('stays on the DOM once its GPU context was lost, or when the user turned the GPU off', () => {
    expect(gpuAction({ ...owner, lost: true })).toBe('none')
    expect(gpuAction({ ...owner, allowed: false, attached: true })).toBe('detach')
  })

  it('holds a single GPU context at most', () => {
    expect(MAX_GPU_TERMINALS).toBe(1)
  })
})
