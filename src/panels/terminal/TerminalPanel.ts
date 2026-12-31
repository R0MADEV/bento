import { t as i18nT } from '../../i18n'
import { Terminal } from 'xterm'
import { FitAddon } from 'xterm-addon-fit'
import { WebLinksAddon } from 'xterm-addon-web-links'
import { SearchAddon } from 'xterm-addon-search'
import { Unicode11Addon } from 'xterm-addon-unicode11'
import { SerializeAddon } from 'xterm-addon-serialize'
import { invoke } from '@tauri-apps/api/core'
import { createOutputAcks } from '../../core/terminal/outputAcks'
import type { EventCallback } from '@tauri-apps/api/event'
import { createListenerScope } from '../../adapters/listenerScope'
import { open as openUrl } from '@tauri-apps/plugin-shell'
import { getTheme, themeNames } from '../../core/terminal/themes'
import { mix, isDark } from '../../core/terminal/color'
import { dimsChanged, gridToDraw, needsClaim, sizeToAsk, type Dims } from '../../core/terminal/dims'
import { createFrameBuffer } from '../../core/terminal/frameBuffer'
import { attachTerminalGpu } from './terminalGpu'
import { attachTerminalFeed } from './terminalFeed'
import { trailing } from '../../ui/helpers/trailing'
import { noteTerminalOutput } from '../../ui/helpers/frameTrace'
import { getThemeName, onThemeChange } from './themePreference'
import { nextTheme } from '../../core/terminal/nextTheme'
import { createActivityTracker } from '../../core/terminal/activityTracker'
import { followActivity, statusOf } from '../../core/terminal/terminalActivity'
import type { AgentStore } from '../../core/terminal/agentStore'
import { parseOsc7Path, toDisplayPath } from '../../core/terminal/osc7'
import { createSearchBar } from './searchBar'
import { createTerminalProfileControls } from './profileControls'
import { takeRequestedProfile } from '../../core/terminal/profiles'
import { askAi } from '../../ui/askAi'
import type { PanelApi } from '../registry'
import { createTerminalFont } from './terminalFontZoom'
import { ZOOM_CHANGE } from '../../ui/helpers/zoom'
import { copyOnSelect, pasteDroppedPaths } from './terminalClipboard'
import 'xterm/css/xterm.css'

const CWD_KEY = (id: string) => `bento.terminal.cwd.${id}`

// Drops the directory remembered for a terminal, so it opens where it is told to.
export const forgetTerminalCwd = (panelId: string): void => {
  try { localStorage.removeItem(CWD_KEY(panelId)) } catch { /* storage unavailable */ }
}

let ptyCounter = 0

function showCommandDoneToast(termRoot: HTMLElement): void {
  const existing = termRoot.querySelector('.term-toast')
  if (existing) return
  const toast = document.createElement('div')
  toast.className = 'term-toast'
  toast.textContent = i18nT('terminal.commandFinished')
  termRoot.appendChild(toast)
  setTimeout(() => toast.remove(), 3000)
}

export interface TerminalPanelHandle {
  element: HTMLElement
  fit: () => void
  focus: () => void
  // Closes the view and kills the terminal's process.
  dispose: () => void
  // Closes the view only: the process keeps running in the daemon, and a
  // panel opened later with the same pty id reattaches to it.
  detach: () => void
  onTitleChange: (cb: (title: string) => void) => () => void
  onReady?: (api: PanelApi) => void
  getCwd: () => string | undefined
  sendInput: (text: string) => void
  getSnapshot: () => string
  writeSnapshot: (data: string) => void
  getPtyId: () => string
  // Resolves once the daemon confirms the spawn: true if it reattached to a
  // still-running terminal (caller must then NOT replay a launch command).
  spawned: Promise<boolean>
}

const DEFAULT_FONT_FAMILY = '"JetBrainsMono Nerd Font", "MesloLGS NF", "FiraCode Nerd Font", "Hack Nerd Font", "CaskaydiaCove Nerd Font", "Symbols Nerd Font", "JetBrains Mono", "Cascadia Code", "Fira Code", Menlo, Monaco, monospace'

export function createTerminalPanel(panelId = '', projectPath = '', onExit?: () => void, execCommand?: string[], store?: AgentStore, stablePtyId?: string, ptyTitle?: string, task?: string): TerminalPanelHandle {
  const root = document.createElement('div')
  root.className = 'terminal-panel'

  const localFontFamily = DEFAULT_FONT_FAMILY

  const term = new Terminal({
    cursorBlink: true,
    cursorStyle: 'bar',
    fontSize: 13,
    fontFamily: localFontFamily,
    fontWeight: '400',
    fontWeightBold: '700',
    // Keep defaults (1.0 / 0): box-drawing and block chars must tile without
    // gaps, otherwise heavily-animated TUIs (catunes' bars/borders) shimmer.
    lineHeight: 1.0,
    letterSpacing: 0,
    allowProposedApi: true,
    // Opaque background: allowTransparency makes the renderer clear-to-transparent
    // and repaint each frame, which flickers on animated fullscreen TUIs.
    allowTransparency: false,
    scrollback: 2000,
    theme: getTheme(getThemeName()),
  })

  let localTheme = getThemeName()
  let followGlobal = true

  let titleCallback: ((title: string) => void) | undefined
  const tracker = createActivityTracker(t => titleCallback?.(t))
  // focusin bubbles from xterm's internal textarea — public API has no onFocus
  const onRootFocus = () => {
    tracker.onFocus()
    invoke('pty_seen', { id }).catch(() => {})
  }
  root.addEventListener('focusin', onRootFocus)


  const applyBackground = (background: string): void => {
    // xterm DOM renderer: update the viewport directly (it doesn't wait for activity)
    const viewport = root.querySelector<HTMLElement>('.xterm-viewport')
    if (viewport) viewport.style.backgroundColor = background
    root.style.backgroundColor = background
    term.refresh(0, term.rows - 1)

    // The group's tab bar uses --surface (derived from the global theme).
    // When the local theme changes, it must be overridden on the .dv-groupview
    // so the header reflects the color of this terminal's new theme.
    const groupView = root.closest<HTMLElement>('.dv-groupview')
    if (groupView) {
      const shade = isDark(background) ? '#ffffff' : '#000000'
      groupView.style.setProperty('--surface', mix(background, shade, 0.05))
    }
  }

  const applyLocalTheme = (name: string): void => {
    const theme = getTheme(name)
    term.options.theme = theme
    applyBackground(theme.background)
  }

  const unsubscribeTheme = onThemeChange(name => {
    if (followGlobal) { localTheme = name; applyLocalTheme(name) }
  })

  const cycleLocalTheme = () => {
    followGlobal = false
    localTheme = nextTheme(localTheme, themeNames)
    applyLocalTheme(localTheme)
  }


  const fitAddon = new FitAddon()
  const searchAddon = new SearchAddon()
  const serializeAddon = new SerializeAddon()
  term.loadAddon(fitAddon)
  term.loadAddon(searchAddon)
  term.loadAddon(serializeAddon)
  term.loadAddon(new Unicode11Addon())
  term.unicode.activeVersion = '11'

  term.loadAddon(new WebLinksAddon((_event, uri) => {
    openUrl(uri).catch(() => {})
  }))

  term.open(root)
  // WebGL while on screen, the DOM renderer otherwise (core/terminal/gpuRenderer).
  const gpu = attachTerminalGpu(term, root)

  fitAddon.fit()

  // The size chosen here, grown by the zoom of the region it sits in.
  const font = createTerminalFont(root, 13)
  const showFont = () => {
    const px = font.shown()
    if (term.options.fontSize !== px) term.options.fontSize = px
  }
  const setFontSize = (size: number) => {
    font.choose(size)
    fit()
  }

  const searchBar = createSearchBar(searchAddon)
  root.appendChild(searchBar.element)

  // Profiles, where they can be used: save how this terminal looks and
  // open another one like it. They were written but mounted nowhere, so
  // there was nowhere to create one.
  const profileControls = createTerminalProfileControls({
    getSettings: () => ({
      shell: currentShell,
      theme: localTheme,
      fontSize: font.chosen(),
      fontFamily: term.options.fontFamily,
    }),
    // The shell can only change on open, so applying a profile here
    // changes what is shown and leaves the shell for the next one.
    onSelect: chosen => {
      applyLocalTheme(chosen.theme)
      setFontSize(chosen.fontSize)
      if (chosen.fontFamily) term.options.fontFamily = chosen.fontFamily
      currentShell = chosen.shell
      profilesPanel.classList.add('hidden')
    },
  })
  const profilesPanel = document.createElement('div')
  profilesPanel.className = 'term-profiles-panel hidden'
  profilesPanel.appendChild(profileControls.element)
  root.appendChild(profilesPanel)

  // A stable id (persisted per agent/panel) lets the daemon reattach to the same
  // terminal after a reload instead of spawning a duplicate.
  const id = stablePtyId || `pty-${++ptyCounter}`
  // Working, waiting or idle, as the daemon works it out for every client.
  const stopActivity = followActivity(id, state => store?.setStatus(id, statusOf(state.activity)))
  store?.register(id, projectPath || 'Terminal')
  let disposed = false
  // How it was closed, for a shell still being opened when it was.
  let endedWith: 'pty_kill' | 'pty_detach' | null = null
  const listeners = createListenerScope()
  const listenTo = <T>(eventName: string, handler: EventCallback<T>): void => { void listeners.listen<T>(eventName, handler) }
  // The PTY starts only once its output listener is in: output sent before it
  // would never be painted, nor acked to the daemon's flow control.
  let markOutputListening = (): void => {}
  const outputListening = new Promise<void>(resolve => { markOutputListening = resolve })

  // Restore the directory the terminal was in last session, so the (restored)
  // prompt matches reality and `lexis ask` / commands run in the right project.
  // Saved cwd (restored terminal) wins; else the session's project folder.
  let lastCwd = (panelId && localStorage.getItem(CWD_KEY(panelId))) || projectPath || ''

  // The profile the palette asked for, if any: its shell rules on open and
  // its look is applied as soon as there's a terminal.
  const profile = takeRequestedProfile()

  const spawnShell = (shellPath: string): Promise<boolean> => {
    const resolved = shellPath === 'auto' ? (navigator.platform.includes('Win') ? 'powershell.exe' : '/bin/sh') : shellPath
    // Closed before its shell was asked for: none is opened. Closed while it
    // was being opened: it is ended again once it exists, or nothing would.
    return outputListening
      .then(async () => {
        if (disposed) return false
        const reattached = await invoke<boolean>('pty_spawn', { id, shell: resolved, rows: term.rows, cols: term.cols, cwd: lastCwd || null, command: execCommand ?? null, title: ptyTitle ?? null, task: task ?? null })
        if (endedWith) invoke(endedWith, { id }).catch(() => {})
        return reattached
      })
      .catch(err => { if (!disposed) term.writeln(`\r\n\x1b[31mError PTY: ${err}\x1b[0m`); return false })
  }

  let currentShell = profile?.shell || 'auto'
  const spawned = spawnShell(currentShell)
  if (profile) {
    applyLocalTheme(profile.theme)
    setFontSize(profile.fontSize)
    if (profile.fontFamily) term.options.fontFamily = profile.fontFamily
  }

  // A freshly-spawned shell discards input written during its startup, so
  // sendInput (Scripts panel) queues commands until the shell is ready —
  // marked ~150ms after its first output (the prompt), with a safety fallback.
  let shellReady = false
  const queuedInput: string[] = []
  const writeInput = (text: string) => invoke('pty_write', { id, data: `${text}\r` }).catch(() => {})
  const markShellReady = () => {
    if (shellReady) return
    shellReady = true
    queuedInput.forEach(writeInput)
    queuedInput.length = 0
  }
  let firstOutputSeen = false
  setTimeout(markShellReady, 1500)

  // OSC 133 shell integration: C = command start, D = command end. Here only to
  // tell a finished command on a hidden panel; whether the terminal is working
  // is the core's (`bento_core::activity`), which reads the same markers.
  let commandRunning = false
  term.parser.registerOscHandler(133, data => {
    if (data.startsWith('C')) commandRunning = true
    const isCommandEnd = commandRunning && data.startsWith('D')
    if (isCommandEnd) {
      commandRunning = false
      const groupView = root.closest<HTMLElement>('.dv-groupview')
      const isVisible = groupView?.classList.contains('dv-active-group') ?? false
      if (!isVisible) showCommandDoneToast(root)
    }
    return true
  })

  // Respect DEC mode 2026 (Synchronized Output): catunes (Ink) brackets each
  // frame in ESC[?2026h..l so terminals show whole frames. xterm.js 5.3 ignores
  // 2026, so a half-frame paints the erased intermediate state → flicker. We
  // buffer and only write complete frames (see splitAtSyncBoundary).
  // Acked once painted: the daemon pauses a flooding program meanwhile.
  const acks = createOutputAcks(chars => { invoke('pty_ack', { id, chars }).catch(() => {}) })
  const frames = createFrameBuffer(text => {
    noteTerminalOutput(text.length)
    term.write(text, () => acks.painted(text.length))
    tracker.onOutput(root.contains(document.activeElement))
  })
  void listeners.listen<string>(`pty-output-${id}`, event => {
    if (!firstOutputSeen) { firstOutputSeen = true; setTimeout(markShellReady, 150) }
    frames.feed(event.payload)
  }).then(markOutputListening)

  // The shell exited on its own (the user typed `exit`): close the panel. Skip
  // if we're already disposing (closing the panel kills the PTY, firing this too).
  // Renamed from the CLI or the phone: the daemon notifies and the tab picks it up.
  // It goes through the tracker and not straight to the title, because the tracker
  // repaints it as soon as output arrives (for the "something new" dot) and would
  // put the old name back. And to the store, so it survives reopening the app.
  listenTo<string>(`pty-title-${id}`, event => {
    if (disposed || !event.payload) return
    tracker.setBase(event.payload)
    store?.setTitle(id, event.payload)
  })
  listenTo(`pty-exit-${id}`, () => { if (!disposed) onExit?.() })
  // Reconnected to the daemon (restarted, or upgraded in place): it replays
  // what the terminal shows, so what is painted now is cleared first.
  listenTo(`pty-reset-${id}`, () => {
    if (disposed) return
    frames.stop()
    term.reset()
  })
  // Off screen for a while, its output is no longer followed (terminalFeed).
  const feed = attachTerminalFeed(id, root, {
    ready: spawned,
    onHiddenOutput: () => tracker.onOutput(false),
    onHiddenDone: () => showCommandDoneToast(root),
    // Hidden, it asked for no size (`sizeToAsk`): back on screen, its own.
    onShown: () => claimSize(),
  })

  term.onData(data => {
    claimSize()
    invoke('pty_write', { id, data }).catch(() => {})
  })

  pasteDroppedPaths(listenTo, root, id)
  copyOnSelect(term, root)

  term.attachCustomKeyEventHandler(e => {
    if (e.type !== 'keydown') return true
    const mod = e.metaKey || e.ctrlKey

    // Ctrl+Tab reaches xterm before window — re-dispatch so the workspace can cycle panels.
    // stopPropagation prevents the native keydown from also reaching onCyclePanelKeydown.
    if (e.ctrlKey && e.key === 'Tab') {
      e.stopPropagation()
      window.dispatchEvent(new CustomEvent('bento:cycle-panel', { detail: { reverse: e.shiftKey } }))
      return false
    }

    const isCopy = mod && e.key === 'c' && term.hasSelection()
    if (isCopy) {
      navigator.clipboard.writeText(term.getSelection()).catch(() => {})
      return false
    }
    const isAskAi = mod && e.shiftKey && e.key.toLowerCase() === 'e' && term.hasSelection()
    if (isAskAi) {
      askAi(`/explica\n\n\`\`\`\n${term.getSelection()}\n\`\`\``, true)
      return false
    }
    if (mod && e.key === 'v') {
      navigator.clipboard.readText().then(text => {
        invoke('pty_write', { id, data: text }).catch(() => {})
      }).catch(() => {})
      return false
    }
    if (mod && e.key === 'f') {
      searchBar.toggle()
      return false
    }
    if (mod && e.key === 'p') {
      profileControls.render()
      profilesPanel.classList.toggle('hidden')
      return false
    }
    if (mod && e.key === 'j') {
      cycleLocalTheme()
      return false
    }
    // Cmd + / - / 0 zoom the region the terminal is in (zoomRegions), which
    // grows its font: the terminal only keeps them from being typed.
    if (mod && ['=', '+', '-', '0'].includes(e.key)) return false
    if (mod && e.key === 'k') {
      term.clear()
      return false
    }
    return true
  })

  // capture:true prevents xterm from scrolling instead of zooming
  root.addEventListener('wheel', e => {
    if (!e.metaKey && !e.ctrlKey) return
    e.preventDefault()
    const delta = e.deltaY < 0 ? 1 : -1
    setFontSize(font.chosen() + delta)
  }, { passive: false, capture: true })

  root.addEventListener('click', () => { term.focus(); claimSize() })
  const onZoomChange = () => fit()
  document.addEventListener(ZOOM_CHANGE, onZoomChange)
  setTimeout(() => term.focus(), 100)

  // Output written while hidden makes xterm 5.3 size its scroll area with a 0px
  // viewport, and nothing re-measures it on show: the wheel jumps hundreds of
  // lines or can't reach the bottom. Reassigning scrollback forces a re-measure.
  const resyncViewport = () => {
    const scrollback = term.options.scrollback ?? 0
    term.options.scrollback = scrollback + 1
    term.options.scrollback = scrollback
  }

  // The same terminal can be open in the CLI and on the phone too, and it has
  // ONE size: the daemon reports it and every client draws at it, so what the
  // agent paints lands in the same cells everywhere. This panel asks for its own
  // size when it is the one in use: when it is laid out or resized, and when the
  // user clicks or types in it. The daemon ignores a size it already has, so no
  // SIGWINCH (and no full repaint of a TUI) is sent for nothing.
  let ownDims: Dims = { rows: 0, cols: 0 }
  // The size it last asked for while on screen.
  let askedDims: Dims | null = null
  let sharedDims: Dims | null = null
  const drawAtSharedSize = () => {
    const grid = gridToDraw(ownDims, sharedDims)
    const isDrawable = grid.rows > 0 && grid.cols > 0
    const isAnotherGrid = dimsChanged({ rows: term.rows, cols: term.cols }, grid)
    if (isDrawable && isAnotherGrid) term.resize(grid.cols, grid.rows)
  }
  const claimSize = () => {
    if (!needsClaim(ownDims, sharedDims)) return
    invoke('pty_resize', { id, ...ownDims }).catch(() => {})
  }
  listenTo<Dims>(`pty-size-${id}`, event => {
    sharedDims = { rows: event.payload.rows, cols: event.payload.cols }
    drawAtSharedSize()
  })

  // While a splitter is dragged the panel changes size on every move, and
  // each size asked for makes the program inside repaint its whole screen:
  // only the size it settles at is asked for.
  const askSize = trailing((dims: Dims) => { invoke('pty_resize', { id, ...dims }).catch(() => {}) }, 80)
  let wasHidden = false
  const fit = () => {
    // requestAnimationFrame ensures the container already has its final size
    requestAnimationFrame(() => {
      // Skip entirely when hidden (display:none → 0×0 px). Calling fitAddon.fit()
      // on an invisible container corrupts xterm's internal state and can send a
      // 0-row SIGWINCH to the PTY, crashing TUI processes like OpenCode.
      if (root.offsetWidth === 0 && root.offsetHeight === 0) { wasHidden = true; return }
      if (wasHidden) { wasHidden = false; resyncViewport() }
      showFont()
      const fitting = fitAddon.proposeDimensions()
      const fits = fitting !== undefined && fitting.rows > 0 && fitting.cols > 0
      if (!fits) return
      ownDims = { rows: fitting.rows, cols: fitting.cols }
      // Ask even if the daemon last reported this very size to someone else.
      const onScreen = getComputedStyle(root).visibility === 'visible'
      const toAsk = sizeToAsk(ownDims, askedDims, onScreen)
      if (toAsk) {
        askedDims = toAsk
        askSize.call(toAsk)
      }
      drawAtSharedSize()
    })
  }

  const observer = new ResizeObserver(fit)
  observer.observe(root)

  const teardown = (ending: 'pty_kill' | 'pty_detach') => {
    disposed = true
    endedWith = ending
    frames.stop()
    askSize.cancel()
    if (panelId && lastCwd) try { localStorage.setItem(CWD_KEY(panelId), lastCwd) } catch { /* storage full */ }
    observer.disconnect()
    listeners.close()
    document.removeEventListener(ZOOM_CHANGE, onZoomChange)
    unsubscribeTheme()
    root.removeEventListener('focusin', onRootFocus)
    stopActivity()
    store?.unregister(id)
    // A panel that already let go of its output has nothing left to detach.
    const isLetGo = ending === 'pty_detach' && !feed.following()
    feed.dispose()
    if (!isLetGo) invoke(ending, { id }).catch(() => {})
    gpu.dispose()
    try { term.dispose() } catch { /* ignore */ }
  }

  const onTitleChange = (cb: (title: string) => void): (() => void) => {
    titleCallback = cb
    const d1 = term.onTitleChange(title => {
      if (title) { tracker.setBase(title); store?.setTitle(id, title) }
    })

    const d2 = term.parser.registerOscHandler(7, data => {
      const path = parseOsc7Path(data)
      if (path) {
        lastCwd = path
        const display = toDisplayPath(path)
        tracker.setBase(display)
        store?.setTitle(id, display)
      }
      return true
    })

    return () => { titleCallback = undefined; d1.dispose(); d2.dispose() }
  }


  // Run a command here: focus and write it + Enter. If the shell is still
  // starting up, queue it (early writes get discarded) and flush when ready.
  const sendInput = (text: string) => {
    term.focus()
    if (shellReady) writeInput(text)
    else queuedInput.push(text)
  }

  return {
    element: root, fit, focus: () => term.focus(), dispose: () => teardown('pty_kill'), detach: () => teardown('pty_detach'), onTitleChange,
    getCwd: () => lastCwd || undefined, sendInput,
    getSnapshot: () => { try { return serializeAddon.serialize({ scrollback: 500 }) } catch { return '' } },
    // A malformed/huge restored snapshot must not throw — that would drop the
    // agent from restore. Worst case the scrollback isn't painted; the agent
    // still restores and resumes.
    writeSnapshot: (data: string) => { if (data) { try { term.write(data) } catch { /* skip unpaintable snapshot */ } } },
    getPtyId: () => id,
    spawned,
  }
}
