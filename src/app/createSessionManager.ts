import type { PanelRegistry } from '../panels/registry'
import type { WorkspaceStateRepository } from '../ports/WorkspaceStateRepository'
import { createWorkspaceView, type WorkspaceView } from './createWorkspaceView'
import { createWindowControls } from '../ui/windowControls'
import { createCommandPalette } from '../ui/commandPalette'
import type { Command } from '../core/command/command'
import { themeNames, themeLabels } from '../core/terminal/themes'
import { setTheme } from '../panels/terminal/themePreference'
import { isMac } from '../ui/helpers/platform'
import { invoke } from '@tauri-apps/api/core'
import { createPanelLauncher } from '../ui/panelLauncher'
import { createAgentStatusBar } from '../ui/agentStatusBar'
import { emitAgentActivate } from '../core/terminal/agentDockState'
import { createHomeView } from './createHomeView'
import { loadProfiles, loadProfilesFromStore, requestProfile } from '../core/terminal/profiles'
import { getDecorations, setDecorations } from '../ui/state/decorationsPreference'
import { setActiveProjectPath } from '../ui/state/activeProject'
import { appT, getAppLocale } from '../core/i18n'
import { changeLocale } from '../i18n/coreLocale'

// A single workspace: one panel layout, optionally bound to a project folder.
// (Multi-project work is handled inside it — the Tasks panel is multi-repo.)
export function createSessionManager(panels: PanelRegistry, stateRepo: WorkspaceStateRepository): HTMLElement {
  const root = document.createElement('div')
  root.className = 'session-manager'
  root.dataset.ready = 'false'
  root.setAttribute('aria-busy', 'true')

  const content = document.createElement('div')
  content.className = 'session-content'

  // Title bar: a thin drag strip overlaid on the top edge so it costs no vertical
  // space (panels fill to the very top). Hovering it reveals the window controls
  // (or macOS traffic lights) and the panel launcher — the workspace navigation.
  const bar = document.createElement('div')
  bar.className = 'session-bar'
  // WKWebView ignores the CSS -webkit-app-region: Tauri only drags from this attribute.
  bar.setAttribute('data-tauri-drag-region', '')

  // Window controls in the hover strip. macOS uses the native traffic lights,
  // but ONLY while the window is decorated — turning decorations off (frameless)
  // makes them vanish, so then (and always on Windows/Linux) we render our own.
  let customControls: HTMLElement | undefined
  const syncWindowChrome = (): void => {
    const useNativeTrafficLights = isMac && getDecorations()
    const wantCustomControls = !useNativeTrafficLights
    if (wantCustomControls && !customControls) { customControls = createWindowControls(); bar.appendChild(customControls) }
    if (!wantCustomControls && customControls) { customControls.remove(); customControls = undefined }
    if (isMac) invoke('set_traffic_lights_visible', { visible: false }).catch(() => {})
  }
  if (isMac) {
    bar.addEventListener('mouseenter', () => { if (getDecorations()) invoke('set_traffic_lights_visible', { visible: true }).catch(() => {}) })
    bar.addEventListener('mouseleave', () => { if (getDecorations()) invoke('set_traffic_lights_visible', { visible: false }).catch(() => {}) })
  }
  syncWindowChrome()

  const body = document.createElement('div')
  body.className = 'session-body'
  content.append(bar, body)

  // ── The single workspace ────────────────────────────────────────
  let view: WorkspaceView | undefined
  let projectPath: string | undefined
  let savedLayout: unknown

  const ensureView = (): WorkspaceView => {
    if (view) return view
    view = createWorkspaceView(panels, {
      savedLayout,
      // Closing the last panel returns to the landing → re-check the home too.
      onChange: () => { persist(); updateHomeVisibility(); syncLauncher() },
      projectPath: () => projectPath,
    })
    view.element.classList.add('session-instance')
    body.appendChild(view.element)
    return view
  }

  // Launcher/home open a panel — or focus it if that type is already open, since
  // the tab bar is hidden and the launcher is the navigation hub.
  const openPanel = (type: string): void => { ensureView().focusOrAddPanel(type) }
  const launcher = createPanelLauncher(openPanel)
  // The launcher lives inside the hover strip (first child; window controls sit
  // to its right), so it costs no persistent space and reveals with the strip.
  bar.prepend(launcher.element)
  const agentStatusBar = createAgentStatusBar({
    onOpenAgents: (id) => {
      openPanel('terminal')
      // Focus the exact clicked agent (the panel is already mounted whenever a
      // chip exists, so it's listening for this).
      if (id) emitAgentActivate(id)
    },
  })

  // Center home, shown only when the workspace has no panels.
  const home = createHomeView({
    onNewSession: () => openPanel('tasks'),
    onResumeAgents: () => openPanel('terminal'),
    onOpenProject: (cwd) => {
      projectPath = cwd
      setActiveProjectPath(projectPath)
      openPanel('terminal')
    },
  })
  body.appendChild(home.element)

  const shell = document.createElement('div')
  shell.className = 'session-shell'
  shell.append(content)
  root.append(shell, agentStatusBar.element)

  const refit = (): void => { requestAnimationFrame(() => view?.fit()) }

  // Debounced saving: layout changes fire in bursts.
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  const persist = (): void => {
    if (saveTimer) clearTimeout(saveTimer)
    saveTimer = setTimeout(() => {
      stateRepo.save({ schemaVersion: 2, projectPath, layout: view?.serialize() }).catch(error => {
        console.error('Could not persist workspace state', error)
      })
    }, 400)
  }

  // The home shows when there is nothing to work on (no panels). The launcher is
  // chrome for working, so it hides whenever the home shows.
  const updateHomeVisibility = (): void => {
    const empty = !view || view.panelTitles().length === 0
    home.element.classList.toggle('hidden', !empty)
    launcher.element.classList.toggle('hidden', empty)
    if (view) view.element.classList.toggle('hidden', empty)
    if (empty) home.refresh()
  }

  // Mark, in the launcher, the panel types already open in the workspace.
  const syncLauncher = (): void => { launcher.setOpenTypes(new Set(view?.panelTypes() ?? [])) }

  const render = (): void => {
    setActiveProjectPath(projectPath)
    if (view) { view.element.classList.remove('hidden'); refit() }
    updateHomeVisibility()
    syncLauncher()
    persist()
  }

  const buildCommands = (): Command[] => {
    const commands: Command[] = [
      { id: 'new-terminal', label: appT('newTerminal'), keywords: ['terminal', 'shell'], run: () => ensureView().addPanel('terminal') },
      ...loadProfiles().map(p => ({
        id: `profile-${p.id}`,
        label: `Terminal: ${p.name}`,
        keywords: ['terminal', 'perfil', 'profile', p.shell, p.theme],
        // The request goes first: the terminal being born picks it up. Opening
        // without asking was what this command did until now, so picking a
        // profile changed nothing.
        run: () => { requestProfile(p.id); ensureView().addPanel('terminal') },
      })),
      { id: 'new-tv', label: appT('newTv'), keywords: ['tv', 'canal'], run: () => ensureView().addPanel('tv') },
      { id: 'new-web', label: appT('newWeb'), keywords: ['web', 'navegador', 'url'], run: () => ensureView().addPanel('web') },
      { id: 'new-notes', label: appT('newNotes'), keywords: ['notas', 'notes', 'texto'], run: () => ensureView().addPanel('notes') },
      { id: 'new-http', label: appT('newHttp'), keywords: ['http', 'api', 'rest', 'postman', 'request'], run: () => ensureView().addPanel('http') },
      { id: 'new-scripts', label: appT('newScripts'), keywords: ['scripts', 'script', 'comandos', 'sh'], run: () => ensureView().addPanel('scripts') },
      { id: 'new-db', label: appT('newDb'), keywords: ['db', 'base de datos', 'database', 'mysql', 'mongo', 'docker'], run: () => ensureView().addPanel('db') },
      { id: 'new-jira', label: appT('newJira'), keywords: ['jira', 'tickets', 'tareas', 'atlassian', 'issues'], run: () => ensureView().addPanel('jira') },
      { id: 'new-docker', label: appT('newDocker'), keywords: ['docker', 'contenedores', 'containers', 'logs'], run: () => ensureView().addPanel('docker') },
      { id: 'new-rules', label: appT('newRules'), keywords: ['reglas', 'rules', 'agents', 'claude', 'codex', 'opencode'], run: () => ensureView().addPanel('rules') },
      { id: 'new-tasks', label: appT('newTasks'), keywords: ['tareas', 'tasks', 'worktree', 'git', 'paralelo'], run: () => ensureView().addPanel('tasks') },
      { id: 'new-review', label: appT('newReview'), keywords: ['review', 'tech review', 'revisar', 'ia', 'ai', 'agente', 'cambios'], run: () => ensureView().addPanel('review') },
      {
        id: 'bind-project', label: appT('bindProject'),
        keywords: ['proyecto', 'project', 'carpeta', 'cwd', 'directorio'],
        run: () => {
          const cwd = view?.activeCwd()
          if (!cwd) return
          projectPath = cwd
          setActiveProjectPath(projectPath)
          render()
        },
      },
    ]
    themeNames.forEach(name => {
      commands.push({ id: `theme-${name}`, label: appT('theme', { name: themeLabels[name] ?? name }), keywords: ['theme', 'color'], run: () => setTheme(name) })
    })
    const decorated = getDecorations()
    commands.push({
      id: 'toggle-decorations',
      label: `${decorated ? '✓' : '○'} ${appT('windowBorders')}`,
      keywords: ['decoraciones', 'bordes', 'frameless', 'tiling', 'wayland', 'ventana'],
      run: () => {
        const next = !getDecorations()
        setDecorations(next)
        invoke('set_decorations', { enabled: next }).catch(() => {})
        syncWindowChrome()
      },
    })
    commands.push(
      { id: 'language-es', label: `${getAppLocale() === 'es' ? '✓' : '○'} ${appT('languageSpanish')}`, keywords: ['idioma', 'language', 'español', 'spanish'], run: () => { void changeLocale('es') } },
      { id: 'language-en', label: `${getAppLocale() === 'en' ? '✓' : '○'} ${appT('languageEnglish')}`, keywords: ['idioma', 'language', 'inglés', 'english'], run: () => { void changeLocale('en') } },
    )
    return commands
  }
  invoke('set_decorations', { enabled: getDecorations() }).catch(() => {})

  stateRepo.load().catch(error => {
    console.error('Could not load workspace state', error)
    return null
  }).then(saved => {
    if (saved) {
      savedLayout = saved.layout
      projectPath = saved.projectPath
      setActiveProjectPath(projectPath)
      if (savedLayout !== undefined) ensureView()
    }
    // Profiles come from the store shared with the daemon; the palette
    // lists them, so they're fetched before building it.
    void loadProfilesFromStore()
    root.appendChild(createCommandPalette(buildCommands))
    render()
    root.dataset.ready = 'true'
    root.setAttribute('aria-busy', 'false')
  })

  return root
}
