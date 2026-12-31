/* global window, navigator, EventTarget, DOMException */
// Injected into every page of the web panel (src-tauri web_panel.rs), before
// the page's own scripts. Chromium gives a page a floating window of its own
// (Document Picture-in-Picture) and opens it by itself when a tab that uses
// the microphone or camera goes out of sight: a webphone keeps its call
// controls there while you work elsewhere. WebKit has neither, so a page here
// gets the same API, backed by a floating window Bento opens for
// `about:blank#bento-pip`. Bento says when the tab goes out of sight or comes
// back (`bentoPip.setHidden`); a floating window it opened then goes away, as
// in Chromium. A browser with its own API is left alone.
(() => {
  if (window.documentPictureInPicture || window.bentoPip) return

  const FLOATING_URL = 'about:blank#bento-pip'
  const DEFAULT_SIZE = 300
  const ENTER = 'enterpictureinpicture'
  const LIVE = 'live'

  const tracks = new Set()
  let enterHandler = null
  let floating = null
  let openedByBento = false

  // Whether the page is in a call: a microphone or camera track still live.
  const isCapturing = () => {
    for (const track of tracks) {
      if (track.readyState === LIVE) return true
    }
    return false
  }

  const devices = navigator.mediaDevices
  if (devices && devices.getUserMedia) {
    const nativeGetUserMedia = devices.getUserMedia.bind(devices)
    devices.getUserMedia = async (constraints) => {
      const stream = await nativeGetUserMedia(constraints)
      for (const track of stream.getTracks()) {
        tracks.add(track)
        track.addEventListener('ended', () => tracks.delete(track))
      }
      return stream
    }
  }

  const isOpen = () => floating !== null && !floating.closed

  const pictureInPicture = new EventTarget()
  pictureInPicture.window = null
  pictureInPicture.requestWindow = async (options = {}) => {
    if (isOpen()) floating.close()
    const width = options.width || DEFAULT_SIZE
    const height = options.height || DEFAULT_SIZE
    const opened = window.open(FLOATING_URL, '_blank', `popup,width=${width},height=${height}`)
    if (!opened) throw new DOMException('No floating window could be opened', 'NotAllowedError')
    floating = opened
    pictureInPicture.window = opened
    opened.addEventListener('pagehide', () => {
      if (floating !== opened) return
      floating = null
      openedByBento = false
      pictureInPicture.window = null
    })
    return opened
  }
  window.documentPictureInPicture = pictureInPicture

  // The page says how to open its floating window by itself; WebKit does not
  // know the action, so Bento keeps it instead of passing it on.
  const session = navigator.mediaSession
  if (session && session.setActionHandler) {
    const nativeSetActionHandler = session.setActionHandler.bind(session)
    session.setActionHandler = (action, handler) => {
      if (action === ENTER) {
        enterHandler = handler
        return
      }
      nativeSetActionHandler(action, handler)
    }
  }

  window.bentoPip = {
    setHidden(hidden) {
      if (hidden) {
        const shouldOpen = enterHandler !== null && isCapturing() && !isOpen()
        if (!shouldOpen) return
        openedByBento = true
        // Run now, in Bento's call, which counts as the user's gesture for
        // the window the handler opens; a page failing to open it breaks
        // nothing here.
        try {
          Promise.resolve(enterHandler({ action: ENTER })).catch(() => {})
        } catch {
          // The page's handler threw: no floating window this time.
        }
        if (!isOpen()) openedByBento = false
        return
      }
      if (openedByBento && isOpen()) floating.close()
    },
  }
})()
