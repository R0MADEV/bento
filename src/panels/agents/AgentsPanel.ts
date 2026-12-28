import { agentSidebarRow } from './agentSidebarRow'
import { attentionOf, followActivity } from '../../core/terminal/terminalActivity'
import { dropLegacyHistory, loadHistory, readSavedSessions, saveHistory, writeSavedSessions, type SavedSession } from './agentStorage'
import { t as i18nT } from '../../i18n'
import { buildAgentRename } from './agentRename'
import { hubSidebarTitle } from './hubTitle'
import { invoke } from '@tauri-apps/api/core'
import { createListenerScope } from '../../adapters/listenerScope'
import { createAgentStore } from '../../core/terminal/agentStore'
import { createTerminalPanel, forgetTerminalCwd, type TerminalPanelHandle } from '../terminal/TerminalPanel'
import { resolveAgentIdentity } from '../../core/ai/agentIdentity'
import { emitAgentDock, AGENT_ACTIVATE_EVENT, type AgentAttention, type AgentDockEntry } from '../../core/terminal/agentDockState'
import { createCollapsibleSidebar, type MiniItem } from '../../ui/collapsibleSidebar'
import { buildResumeCmd } from './agentResume'
import { agentLocation, applyRunningAgent, type RunningAgent } from './runningAgent'
import { isDefaultAgentName, nextAgentName } from './agentName'
import { scopeOfTask, shouldAdoptTerminal, slotsToDrop } from './terminalAdoption'
import { everyWhileVisible } from '../../ui/helpers/everyWhileVisible'
import { mapWithConcurrency } from '../../core/git/rebaseWorkflow'

// How many terminals are asked which agent they run at the same time.
const PROBES_AT_ONCE = 4

const MAX_AGENTS = 20

export interface AgentsPanelOptions {
  // Namespace for this panel's localStorage (sessions + sidebar state). Lets a
  // per-worktree panel keep its own agents, isolated from the global one.
  storageScope?: string
  // Whether to broadcast agents to the global dock/status bar. Off for embedded
  // per-worktree panels so they don't pollute the global agent list.
  publishToDock?: boolean
  // The worktree a task's docked panel belongs to: its terminals are opened
  // for that task and it takes the task's terminals opened elsewhere (CLI).
  task?: string
}



export interface AgentSlot {
  num: number
  customName: string
  cmd?: string
  sessionId?: string
  // CLAUDE_CONFIG_DIR the agent ran with: the account to resume it in.
  configDir?: string
  // Folder the agent was launched from, and the branch it is on there.
  cwd?: string
  branch?: string
  // Stable, persisted pty id so a reload reattaches to the same daemon terminal.
  ptyId: string
  handle: TerminalPanelHandle
  slot: HTMLDivElement
  titleCleanup: () => void
  // herdr model: when the shell/process exits we keep the slot (marked exited)
  // instead of removing it — the user closes it with ×. Runtime-only; on restore
  // the agent is relaunched (resumed), so this isn't persisted.
  exited?: boolean
}

// A terminal that cannot hand over its scrollback is saved as empty.
function snapshotOf(slot: AgentSlot): string {
  try { return slot.handle.getSnapshot() } catch { return '' }
}

// `dispose` closes the panel and leaves its agents running in the daemon
// (reopening reattaches); `kill` also ends them, for when their folder is gone.
/** How many times `show` looks for a terminal before giving up, and how far apart. */
const SHOW_ATTEMPTS = 10
const SHOW_RETRY_MS = 300

export function createAgentsPanel(projectPath = '', opts: AgentsPanelOptions = {}): { element: HTMLElement; fit: () => void; persist: () => void; dispose: () => void; kill: () => void; setActive: (active: boolean) => void; onVisibilityChange: (visible: boolean) => void; show: (ptyId: string) => Promise<void> } {
  const { storageScope = 'bento.agents', publishToDock = true, task } = opts
  const taskScope = scopeOfTask(task)
  const sessionsKey = `${storageScope}.sessions`   // resume metadata → localStorage
  const store = createAgentStore()
  const slots: AgentSlot[] = []
  let activeIndex = -1
  let agentCounter = 0
  let isEditing = false
  let initialized = false
  // Once disposed the hub must never persist again: dispose already flushed the
  // final state, and any late persist (a stray navigate/debounce on the dead hub)
  // would clobber it with an empty list.
  let disposed = false

  // Attention flags for background agents that need the user's eyes, keyed by
  // the terminal's id. Whether one calls for the user is the core's
  // (`bento_core::activity`): it rang the bell, or went quiet mid-work. The
  // agent on screen never shows one, and viewing it tells the daemon so.
  const attention = new Map<string, AgentAttention>()

  // An agent shows the folder it was launched from; a plain shell, its title.
  const locationOf = (slot: AgentSlot, title: string): string =>
    slot.cwd ? agentLocation(slot.cwd, slot.branch) : title

  const publishDock = (): void => {
    if (!publishToDock) return
    const entries: AgentDockEntry[] = []
    for (const [index, entry] of store.getAll().entries()) {
      const slot = slots[index]
      // Only advertise live agents: an exited (✕) pane stays in the sidebar for
      // resume but must not inflate the dock's agent count.
      if (!slot || slot.exited) continue
      entries.push({
        id: entry.id,
        name: slot.customName ?? entry.title,
        cwd: locationOf(slot, entry.title),
        cmd: slot.cmd,
        status: entry.status,
        attention: attention.get(entry.id),
        active: index === activeIndex,
      })
    }
    emitAgentDock(entries)
  }

  // Persists the agents in two stores (herdr-style):
  // getSnapshot is expensive, so persistSessions() coalesces render-driven calls;
  // persistNow() flushes immediately for critical events (capture, dispose, unload).
  let persistTimer: ReturnType<typeof setTimeout> | undefined
  const persistNow = () => {
    if (persistTimer) { clearTimeout(persistTimer); persistTimer = undefined }
    // A disposed hub already flushed its final state; a late persist would clobber
    // it with an empty list. Not yet initialized → nothing to save yet.
    if (disposed || !initialized) return
    const entries = store.getAll()
    const sessions: SavedSession[] = slots.map((slot, i) => ({
      name: slot.customName,
      cwd: slot.cwd || slot.handle.getCwd() || entries[i]?.title || '',
      cmd: slot.cmd,
      sessionId: slot.sessionId,
      ptyId: slot.ptyId,
      configDir: slot.configDir,
    }))
    writeSavedSessions(sessionsKey, sessions)
    const snapshots: string[] = []
    for (const slot of slots) snapshots.push(snapshotOf(slot))
    saveHistory(storageScope, snapshots)
  }
  const persistSessions = () => {
    if (persistTimer || !initialized) return
    persistTimer = setTimeout(() => { persistTimer = undefined; persistNow() }, 1500)
  }


  const root = document.createElement('div')
  root.className = 'agents-hub'

  // ── Sidebar ───────────────────────────────────────────────────
  const cs = createCollapsibleSidebar({
    storageKey: storageScope,
    title: hubSidebarTitle(Boolean(task)),
    defaultWidth: 220,
    minWidth: 160,
    minRemaining: 320,
    container: root,
    onToggle: () => setTimeout(() => slots[activeIndex]?.handle.fit?.(), 210),
  })

  const newBtn = document.createElement('button')
  newBtn.className = 'agents-new-btn'
  newBtn.textContent = `+ ${i18nT('agents.newAgent')}`
  newBtn.addEventListener('click', () => addAgent())
  cs.footer.appendChild(newBtn)

  // ── Terminal area ──────────────────────────────────────────────
  const termArea = document.createElement('div')
  termArea.className = 'agents-term-area'

  const emptyMsg = document.createElement('div')
  emptyMsg.className = 'agents-hub-empty'
  emptyMsg.innerHTML = `<span>${i18nT('agents.noTerminals')}</span><span class="agents-empty-hint">${i18nT('agents.noTerminalsHint')}</span>`
  termArea.appendChild(emptyMsg)

  root.append(cs.element, cs.resizer, termArea)

  // ── Inline name edit ──────────────────────────────────────────
  const startRename = buildAgentRename({
    setEditing: editing => { isEditing = editing },
    onRenamed: () => { persistNow(); renderSidebar() },
  })

  const refreshMiniItems = () => {
    const items: MiniItem[] = []
    for (const [i, entry] of store.getAll().entries()) {
      const name = slots[i]?.customName ?? ''
      items.push({
        label: entry.title ? `${name}\n${entry.title}` : name,
        dot: attention.get(entry.id) ?? entry.status,
        active: i === activeIndex,
        onClick: () => activateAgent(i),
      })
    }
    cs.setMiniItems(items)
  }

  const renderSidebar = () => {
    if (isEditing) return
    cs.list.innerHTML = ''
    const entries = store.getAll()
    publishDock()

    newBtn.disabled = entries.length >= MAX_AGENTS
    persistSessions()
    refreshMiniItems()

    for (let i = 0; i < entries.length; i++) {
      const entry = entries[i]
      const slot = slots[i]
      if (!slot) continue
      const li = agentSidebarRow({
        name: slot.customName,
        status: entry.status,
        title: entry.title,
        location: locationOf(slot, entry.title),
        isActive: i === activeIndex,
        exited: Boolean(slot.exited),
        attention: attention.get(entry.id),
        onRename: nameEl => startRename(slot, nameEl),
        onClose: () => removeAgent(i),
        onActivate: () => activateAgent(i),
      })
      cs.list.appendChild(li)
    }
  }

  // ── Status → soft 'blocked' attention flag ─────────────────────
  // The precise 'bell' flag is set from the terminal bell (see addAgent).
  store.onChange(() => renderSidebar())

  // ── Activate agent by index ────────────────────────────────────
  // Does NOT call renderSidebar — only patches the CSS active class so that
  // the existing nameEl DOM nodes stay connected (required for dblclick → rename).
  const activateAgent = (index: number) => {
    if (activeIndex >= 0 && slots[activeIndex]) {
      slots[activeIndex].slot.classList.remove('active')
    }
    activeIndex = index
    if (slots[index]) {
      emptyMsg.hidden = true
      slots[index].slot.classList.add('active')
      slots[index].handle.fit?.()
      slots[index].handle.focus?.()
    }
    // Viewing an agent clears its attention flag. activateAgent must not call
    // renderSidebar (it would detach nameEl mid-dblclick), so patch in place.
    const activeId = slots[index]?.handle.getPtyId()
    if (activeId) {
      attention.delete(activeId)
      invoke('pty_seen', { id: activeId }).catch(() => {})
    }
    cs.list.querySelectorAll<HTMLElement>('.agents-sidebar-item').forEach((li, i) => {
      const isActive = i === index
      li.classList.toggle('active', isActive)
      if (isActive) {
        li.removeAttribute('data-attention')
        li.querySelector('.agents-sidebar-badge')?.remove()
      }
    })
    refreshMiniItems()
    publishDock()
  }

  // ── Add agent ─────────────────────────────────────────────────
  // Name an agent after the CLI it runs, while it still has its default name.
  const renameForAgent = (agentSlot: AgentSlot, cmd: string) => {
    const defaultName = isDefaultAgentName(agentSlot.customName) ? agentSlot.customName : ''
    const { name } = resolveAgentIdentity(agentSlot.customName, defaultName, cmd)
    if (name === agentSlot.customName) return
    agentSlot.customName = name
    void invoke('pty_set_title', { id: agentSlot.ptyId, title: name })
    renderSidebar()
  }

  const addAgent = (savedName?: string, savedCwd?: string, savedCmd?: string, savedSessionId?: string, savedSnapshot?: string, savedPtyId?: string, savedConfigDir?: string) => {
    if (slots.length >= MAX_AGENTS) return

    const num = ++agentCounter
    const defaultName = nextAgentName(slots.map(s => s.customName))
    // Stable id so a reload reattaches to the same daemon terminal instead of
    // spawning a duplicate. Reuse the persisted one on restore; else mint a new one.
    const ptyId = savedPtyId || `pty-agent-${crypto.randomUUID()}`

    const slot = document.createElement('div')
    slot.className = 'agents-term-slot'
    termArea.appendChild(slot)

    // An agent's session only resumes in the folder it was launched from, so
    // that folder beats whatever directory this terminal remembered.
    const panelId = `agent-${num}`
    const resumesInItsFolder = Boolean(savedCmd && savedCwd)
    if (resumesInItsFolder) forgetTerminalCwd(panelId)

    const handle = createTerminalPanel(
      panelId,
      savedCwd || projectPath,
      // Process exited: mark the slot (herdr keeps the pane), don't remove it.
      () => markAgentExited(slots.findIndex(s => s.handle === handle)),
      undefined,
      store,
      ptyId,
      savedName || defaultName, task,
    )

    slot.appendChild(handle.element)

    const agentSlot: AgentSlot = {
      num,
      customName: savedName || defaultName,
      cmd: savedCmd,
      sessionId: savedSessionId,
      configDir: savedConfigDir,
      cwd: savedCmd ? savedCwd : undefined,
      ptyId,
      handle,
      slot,
      titleCleanup: () => {},
    }
    const offTitle = handle.onTitleChange(() => renderSidebar())
    // Renamed from the CLI or the phone: the agent's name and the pty's
    // title are the same name, and until now it only travelled outwards from here
    // (`pty_set_title`). On the way back, the list kept the old one.
    const remoteTitle = createListenerScope()
    void remoteTitle.listen<string>(`pty-title-${ptyId}`, event => {
      const name = event.payload.trim()
      if (!name || name === agentSlot.customName) return
      agentSlot.customName = name
      persistNow()
      renderSidebar()
    })
    const stopAttention = followActivity(ptyId, state => {
      const isOnScreen = slots[activeIndex]?.handle.getPtyId() === ptyId
      const wanted = isOnScreen ? undefined : attentionOf(state.attention)
      if (wanted === attention.get(ptyId)) return
      attention.delete(ptyId)
      if (wanted) attention.set(ptyId, wanted)
      renderSidebar()
    })
    agentSlot.titleCleanup = () => { offTitle(); stopAttention(); remoteTitle.close() }

    if (savedCmd || savedSnapshot) {
      void handle.spawned.then(reattached => {
        // Reattached to a still-running terminal in the daemon: the agent (or
        // shell) is already there, so replaying its command/scrollback would
        // double it. The daemon replays the live scrollback for us.
        if (reattached) return
        if (savedCmd) {
          void buildResumeCmd(savedCmd, savedCwd || projectPath, savedSessionId, savedConfigDir).then(cmd => {
            // If the command contains --resume / --session the stored sessionId is
            // still valid. Otherwise the session file no longer exists (or was
            // never known): the stale id is dropped and the daemon's probe
            // (`pty_agent`) brings the new one.
            const isResuming = cmd.includes('--resume') || cmd.includes('--session') || cmd.includes(' resume ')
            // A resuming agent replays the whole conversation itself; painting the
            // saved snapshot too would double it (and mis-render it at another width).
            // Only restore the snapshot when there's no replay.
            if (!isResuming && savedSnapshot) handle.writeSnapshot(savedSnapshot)
            handle.sendInput(cmd)
            if (!isResuming) agentSlot.sessionId = undefined
          })
        } else if (savedSnapshot) {
          // Plain shell (no agent to replay): restore its scrollback for context.
          handle.writeSnapshot(savedSnapshot)
        }
      })
    }

    slots.push(agentSlot)

    activateAgent(slots.length - 1)
  }

  // ── Process exited ────────────────────────────────────────────
  // herdr keeps a pane whose process died (marked exited) instead of removing
  // it, so the agent survives — in the list and in persistence — until the user
  // closes it with ×. Persist so a mass exit (app reload) can't lose agents.
  const markAgentExited = (index: number) => {
    const s = slots[index]
    if (!s || s.exited) return
    s.exited = true
    renderSidebar()
    persistNow()
  }

  // ── Remove agent ──────────────────────────────────────────────
  const removeAgent = (index: number) => {
    if (index < 0 || index >= slots.length) return
    const s = slots[index]
    attention.delete(s.handle.getPtyId())
    s.titleCleanup()
    s.handle.dispose?.()
    s.slot.remove()
    slots.splice(index, 1)

    if (slots.length === 0) {
      activeIndex = -1
      emptyMsg.hidden = false
    } else {
      activateAgent(Math.min(index, slots.length - 1))
    }
    renderSidebar()
  }


  // ── Fit ───────────────────────────────────────────────────────
  const fit = () => {
    if (activeIndex >= 0) slots[activeIndex]?.handle.fit?.()
  }

  // Save agents synchronously if the page is torn down (reload/close) before a
  // clean dispose runs — otherwise a just-created agent could be lost.
  const onBeforeUnload = () => persistNow()
  window.addEventListener('beforeunload', onBeforeUnload)

  // Dock chip click → focus that exact agent here (see agentStatusBar). Only the
  // dock-publishing (global) panel listens; worktree panels aren't in the dock.
  const onActivateRequest = (e: Event): void => {
    const index = slots.findIndex(s => s.handle.getPtyId() === (e as CustomEvent<string>).detail)
    if (index >= 0) activateAgent(index)
  }
  if (publishToDock) window.addEventListener(AGENT_ACTIVATE_EVENT, onActivateRequest)

  // ── Dispose ───────────────────────────────────────────────────
  const teardown = (ending: 'detach' | 'dispose') => {
    stopAdopting()
    window.removeEventListener('beforeunload', onBeforeUnload)
    if (publishToDock) window.removeEventListener(AGENT_ACTIVATE_EVENT, onActivateRequest)
    persistNow()
    disposed = true   // block any late persist from clobbering the saved list
    for (const s of slots) { s.titleCleanup(); s.handle[ending]() }
    slots.length = 0
    // No agents are live once disposed — clear the dock (don't re-seed from
    // persisted sessions, which would show closed agents).
    if (publishToDock) emitAgentDock([])
  }

  // Restore previously open agents, or start with one fresh agent. Metadata comes
  // from localStorage (sync); scrollback comes from a file (async). A missing/
  // corrupt history just means agents restore without their old scrollback.
  const savedSessions = readSavedSessions(sessionsKey)
  dropLegacyHistory(storageScope)

  const restoreFrom = (history: string[]): void => {
    if (disposed) return
    try {
      savedSessions.forEach((s, i) => {
        // One bad entry must not abort the whole restore — otherwise the rest are
        // lost and the panel reopens with 1.
        try { addAgent(s.name, s.cwd || projectPath, s.cmd, s.sessionId, history[i], s.ptyId, s.configDir) }
        catch { /* skip this agent, keep restoring the others */ }
      })
      if (slots.length === 0) addAgent()
    } finally {
      // Always mark ready, even if restore threw: a false `initialized` silently
      // disables all persistence (nothing would ever be saved again).
      initialized = true
    }
  }

  if (savedSessions.length === 0) {
    restoreFrom([])
  } else {
    // Agents are coming from the async history load — hide the empty state so it
    // doesn't flash, then restore once the scrollback file resolves.
    emptyMsg.hidden = true
    void loadHistory(storageScope).then(restoreFrom)
  }

  // Adopt terminals created from mobile (or CLI) that the daemon knows about but
  // this panel doesn't. Runs periodically so mobile-spawned shells appear here.
  const adoptDaemonTerminals = async () => {
    if (!initialized) return
    try {
      const list = await invoke<Array<{ id: string; title: string; cwd: string; scope: string | null }>>('pty_list')
      // Closed while asking: adopting now would open terminals nobody closes.
      if (disposed) return
      for (const index of slotsToDrop(slots, list)) removeAgent(index)

      // Adopt new terminals not yet tracked: general ones into the main hub,
      // a task's into that task's hub (see shouldAdoptTerminal).
      const knownIds = new Set(slots.map(s => s.ptyId))
      for (const t of list) {
        if (!shouldAdoptTerminal(t, knownIds, { adoptsGeneral: publishToDock, scope: taskScope() })) continue
        addAgent(t.title || 'Mobile shell', t.cwd || projectPath, undefined, undefined, undefined, t.id)
      }
    } catch { /* daemon not ready */ }
  }
  // The branch of the folder the agent runs in. Returns whether it changed.
  const refreshBranch = async (agentSlot: AgentSlot): Promise<boolean> => {
    if (!agentSlot.cwd) return false
    const branch = await invoke<string>('git_current_branch', { path: agentSlot.cwd }).catch(() => '')
    if (branch === agentSlot.branch) return false
    agentSlot.branch = branch
    return true
  }

  // Ask the daemon which agent each terminal runs and on which session: the one
  // source of it, shared with the CLI and the phone. Read from the process, so
  // it catches agents launched any way (an alias like `claude20`, history,
  // autocomplete), and without it nothing is saved to resume them after a restart.
  const probeRunningAgents = async () => {
    if (!initialized) return
    // A few terminals at a time: one after the other, with eight agents a
    // rename or a branch change showed up seconds late.
    await mapWithConcurrency(slots.filter(s => !s.exited), PROBES_AT_ONCE, async agentSlot => {
      const running = await invoke<RunningAgent | null>('pty_agent', { id: agentSlot.ptyId }).catch(() => null)
      if (disposed) return
      const previousCmd = agentSlot.cmd
      const changed = applyRunningAgent(agentSlot, running)
      const branchChanged = await refreshBranch(agentSlot)
      if (disposed) return
      if (changed || branchChanged) renderSidebar()
      if (!changed) return
      const cmd = agentSlot.cmd
      const isNewAgent = cmd !== undefined && cmd !== previousCmd
      if (isNewAgent) renameForAgent(agentSlot, cmd)
      persistNow()
    })
  }
  // Only while the window can be seen: hidden, nothing here is painted.
  // One round at a time: with a slow daemon a new one started every 4 s
  // while the last was still waiting, and they piled up.
  let polling = false
  const pollDaemon = async (): Promise<void> => {
    if (polling) return
    polling = true
    try { await adoptDaemonTerminals(); await probeRunningAgents() } finally { polling = false }
  }
  // Polled only while this hub is on screen: a task's hub behind another
  // worktree, or a tab not shown, has nothing to update.
  let stopPolling: (() => void) | null = everyWhileVisible(() => { void pollDaemon() }, 4000)
  const stopAdopting = (): void => { stopPolling?.(); stopPolling = null }
  const setActive = (active: boolean): void => {
    if (disposed) return
    if (!active) { stopAdopting(); return }
    if (stopPolling) return
    void pollDaemon()
    stopPolling = everyWhileVisible(() => { void pollDaemon() }, 4000)
  }

  // Flush current agents to storage without tearing them down. Lets an embedding
  // host (e.g. the Tasks worktree terminal) save on navigation, so idle agents
  // survive even if dispose never fires (abrupt close).
  const persist = () => persistNow()

  // Brings terminal `ptyId` into view. One the daemon just opened here (a
  // review's agent) is adopted first rather than at the next poll; a hub
  // still restoring gets a few tries.
  const show = async (ptyId: string): Promise<void> => {
    for (let attempt = 0; attempt < SHOW_ATTEMPTS && !disposed; attempt++) {
      const index = slots.findIndex(s => s.ptyId === ptyId)
      if (index >= 0) { activateAgent(index); return }
      await adoptDaemonTerminals()
      if (slots.some(s => s.ptyId === ptyId)) continue
      await new Promise(resolve => setTimeout(resolve, SHOW_RETRY_MS))
    }
  }

  return { element: root, fit, persist, setActive, onVisibilityChange: setActive, dispose: () => teardown('detach'), kill: () => teardown('dispose'), show }
}
