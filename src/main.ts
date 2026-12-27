import 'dockview-core/dist/styles/dockview.css'
import './styles.css'
import { createPanelRegistry } from './panels/registry'
import { tvPanelDefinition } from './panels/tv/definition'
import { agentsPanelDefinition } from './panels/agents/definition'

import { webPanelDefinition } from './panels/web/definition'
import { notesPanelDefinition } from './panels/notes/definition'
import { httpPanelDefinition } from './panels/http/definition'
import { scriptsPanelDefinition } from './panels/scripts/definition'
import { dbPanelDefinition } from './panels/db/definition'
import { jiraPanelDefinition } from './panels/jira/definition'
import { dockerPanelDefinition } from './panels/docker/definition'
import { vaultPanelDefinition } from './panels/vault/definition'
import { tasksPanelDefinition } from './panels/tasks/definition'
import { diffPanelDefinition } from './panels/diff/definition'
import { reviewPanelDefinition } from './panels/review/definition'
import { remotePanelDefinition } from './panels/remote/definition'
import { M3UChannelRepository } from './adapters/M3UChannelRepository'
import { IptvOrgChannelRepository } from './adapters/IptvOrgChannelRepository'
import { LocalStorageFavoritesRepository } from './adapters/LocalStorageFavoritesRepository'
import { TauriWorkspaceStateRepository } from './adapters/TauriWorkspaceStateRepository'
import { createSessionManager } from './app/createSessionManager'
import { createAiChat } from './ui/aiChat'
import { getThemeName, applyAppTheme } from './panels/terminal/themePreference'
import { getUiZoom } from './ui/helpers/zoom'
import { isMac } from './ui/helpers/platform'
import { invoke } from '@tauri-apps/api/core'
import { setBackend, tauriBackend } from './core/transport'
import { adoptCoreLocale } from './i18n/coreLocale'
import { autoStartRemote } from './panels/remote/autoStart'
import { startFrameTrace } from './ui/helpers/frameTrace'
import { followCiTurns } from './core/git/ciNotices'
import { showOsNotification } from './adapters/osNotification'

setBackend(tauriBackend(invoke))

// The language is shared with the CLI through the core: take it, and paint
// again in it when the CLI changed it since the last launch.
void adoptCoreLocale().then(changed => { if (changed) location.reload() })

// Tell when a pull request's CI passes or fails, whichever panel is open.
followCiTurns(notice => { void showOsNotification(notice) })

// Auto-start remote control on every launch (Tailscale if available)
void autoStartRemote()
void startFrameTrace()

// Web panels live in Rust state and survive a frontend reload as orphans — clean them up
invoke('web_panel_close_all').catch(() => {})

// Terminal scrollback is no longer persisted; drop any old history keys to free localStorage.
for (const key of Object.keys(localStorage)) {
  if (!key.startsWith('bento.terminal.history.')) continue
  localStorage.removeItem(key)
}

// Tint the whole UI with the saved theme on startup
applyAppTheme(getThemeName())

// Global UI zoom: Cmd/Ctrl + / - / 0
const ZOOM_KEY = 'bento.zoom'
const ZOOM_STEP = 0.1
const clampZoom = (z: number): number => Math.max(0.5, Math.min(4, Math.round(z * 10) / 10))
const applyZoom = (z: number): void => {
  const v = clampZoom(z)
  document.documentElement.style.setProperty('--bento-zoom', String(v))
  localStorage.setItem(ZOOM_KEY, String(v))
  window.dispatchEvent(new CustomEvent('bento:zoom-change'))
}
const savedZoom = parseFloat(localStorage.getItem(ZOOM_KEY) ?? '1')
if (savedZoom !== 1) applyZoom(savedZoom)

document.addEventListener('keydown', e => {
  if (!e.metaKey && !e.ctrlKey) return
  const current = getUiZoom()
  if (e.key === '=' || e.key === '+') { e.preventDefault(); applyZoom(current + ZOOM_STEP) }
  else if (e.key === '-') { e.preventDefault(); applyZoom(current - ZOOM_STEP) }
  else if (e.key === '0') { e.preventDefault(); applyZoom(1) }
})

// On macOS the title bar is an overlay: leave room for the traffic lights
if (isMac) {
  document.body.classList.add('is-mac')
}

// Composition root: injects dependencies, registers panels, mounts the app.
// Lightweight base = Spanish M3U (bundled). Worldwide = iptv-org on demand.
const channelRepo = new M3UChannelRepository(() => import('./assets/tv.m3u?raw').then(module => module.default))
const worldRepo = new IptvOrgChannelRepository()
const favoritesRepo = new LocalStorageFavoritesRepository()
const stateRepo = new TauriWorkspaceStateRepository()

const panels = createPanelRegistry()
panels.register(tvPanelDefinition(channelRepo, favoritesRepo, worldRepo))
panels.register(agentsPanelDefinition())
panels.register(webPanelDefinition)
panels.register(notesPanelDefinition)
panels.register(httpPanelDefinition)
panels.register(scriptsPanelDefinition)
panels.register(dbPanelDefinition)
panels.register(jiraPanelDefinition)
panels.register(dockerPanelDefinition)
panels.register(vaultPanelDefinition)
panels.register(tasksPanelDefinition)
panels.register(diffPanelDefinition)
panels.register(reviewPanelDefinition)
panels.register(remotePanelDefinition)

const app = document.getElementById('app')!
app.appendChild(createSessionManager(panels, stateRepo))
app.appendChild(createAiChat())
