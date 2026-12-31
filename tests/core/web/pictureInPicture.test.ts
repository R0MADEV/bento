// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import shim from '../../../src/core/web/pictureInPicture.js?raw'

// Chromium gives pages a floating window of their own (Document Picture-in-
// Picture), and opens it by itself when a tab in a call goes out of sight; a
// webphone uses it to keep its call controls on screen. WebKit has neither:
// the panel's pages get this shim, backed by a floating window Bento opens.

interface Floating {
  closed: boolean
  close: () => void
  addEventListener: (name: string, listener: () => void) => void
  fire: (name: string) => void
}

function floatingWindow(): Floating {
  const listeners = new Map<string, Array<() => void>>()
  const floating: Floating = {
    closed: false,
    close: vi.fn(() => { floating.closed = true; floating.fire('pagehide') }),
    addEventListener: (name, listener) => { listeners.set(name, [...(listeners.get(name) ?? []), listener]) },
    fire: name => { for (const listener of listeners.get(name) ?? []) listener() },
  }
  return floating
}

type Page = Window & {
  documentPictureInPicture?: { requestWindow: (options?: { width?: number, height?: number }) => Promise<Floating>, window: Floating | null }
  bentoPip?: { setHidden: (hidden: boolean) => void }
}

const page = window as Page
let opened: Floating[]
let nativeActions: string[]
let tracks: Array<{ readyState: string, addEventListener: () => void }>

function install(): void {
  new Function(shim)()
}

async function startCall(): Promise<void> {
  await navigator.mediaDevices.getUserMedia({ audio: true })
}

beforeEach(() => {
  opened = []
  nativeActions = []
  tracks = [{ readyState: 'live', addEventListener: () => {} }]
  delete page.documentPictureInPicture
  delete page.bentoPip
  page.open = vi.fn(() => {
    const floating = floatingWindow()
    opened.push(floating)
    return floating as unknown as Window
  })
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: { getUserMedia: vi.fn(async () => ({ getTracks: () => tracks })) },
  })
  Object.defineProperty(navigator, 'mediaSession', {
    configurable: true,
    value: { setActionHandler: vi.fn((action: string) => { nativeActions.push(action) }) },
  })
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('picture-in-picture for the panel pages', () => {
  it('gives a page the floating window chromium would, at the size it asks', async () => {
    install()
    const floating = await page.documentPictureInPicture!.requestWindow({ width: 300, height: 240 })
    expect(page.open).toHaveBeenCalledWith('about:blank#bento-pip', '_blank', 'popup,width=300,height=240')
    expect(floating).toBe(opened[0])
    expect(page.documentPictureInPicture!.window).toBe(opened[0])
  })

  it('keeps a browser that has its own untouched', () => {
    const own = { requestWindow: vi.fn(), window: null }
    page.documentPictureInPicture = own as never
    install()
    expect(page.documentPictureInPicture).toBe(own)
    expect(page.bentoPip).toBeUndefined()
  })

  it('opens the page floating window once its tab in a call goes out of sight', async () => {
    install()
    const enter = vi.fn(() => page.documentPictureInPicture!.requestWindow({ width: 300, height: 300 }))
    navigator.mediaSession.setActionHandler('enterpictureinpicture' as MediaSessionAction, enter)
    await startCall()
    page.bentoPip!.setHidden(true)
    expect(enter).toHaveBeenCalledTimes(1)
    expect(opened).toHaveLength(1)
    expect(nativeActions).not.toContain('enterpictureinpicture')
  })

  it('opens nothing for a tab that is not in a call', () => {
    install()
    const enter = vi.fn()
    navigator.mediaSession.setActionHandler('enterpictureinpicture' as MediaSessionAction, enter)
    page.bentoPip!.setHidden(true)
    expect(enter).not.toHaveBeenCalled()
  })

  it('opens nothing once the call ended', async () => {
    install()
    const enter = vi.fn()
    navigator.mediaSession.setActionHandler('enterpictureinpicture' as MediaSessionAction, enter)
    await startCall()
    tracks[0].readyState = 'ended'
    page.bentoPip!.setHidden(true)
    expect(enter).not.toHaveBeenCalled()
  })

  it('closes the floating window it opened once the tab is seen again', async () => {
    install()
    navigator.mediaSession.setActionHandler('enterpictureinpicture' as MediaSessionAction, () => { void page.documentPictureInPicture!.requestWindow() })
    await startCall()
    page.bentoPip!.setHidden(true)
    page.bentoPip!.setHidden(false)
    expect(opened[0].close).toHaveBeenCalled()
    expect(page.documentPictureInPicture!.window).toBeNull()
  })

  it('leaves open a floating window the user asked for', async () => {
    install()
    await page.documentPictureInPicture!.requestWindow()
    page.bentoPip!.setHidden(true)
    page.bentoPip!.setHidden(false)
    expect(opened[0].close).not.toHaveBeenCalled()
  })

  it('does not open a second one while one is open', async () => {
    install()
    const enter = vi.fn(() => { void page.documentPictureInPicture!.requestWindow() })
    navigator.mediaSession.setActionHandler('enterpictureinpicture' as MediaSessionAction, enter)
    await startCall()
    page.bentoPip!.setHidden(true)
    page.bentoPip!.setHidden(true)
    expect(enter).toHaveBeenCalledTimes(1)
  })

  it('passes every other media session action on to the browser', () => {
    install()
    navigator.mediaSession.setActionHandler('play', () => {})
    expect(nativeActions).toEqual(['play'])
  })
})
