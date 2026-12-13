import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { spawn, spawnSync } from 'node:child_process'
import { connect } from 'node:net'

const app = process.env.BENTO_E2E_APP ?? resolve('src-tauri', 'target', 'debug', process.platform === 'win32' ? 'bento.exe' : 'bento')
const provider = process.env.BENTO_E2E_PROVIDER ?? 'embedded'
const embeddedPort = process.env.BENTO_E2E_PORT ?? '4445'
const driverUrl = process.env.BENTO_E2E_DRIVER_URL ?? `http://127.0.0.1:${provider === 'embedded' ? embeddedPort : '4444'}`
const root = mkdtempSync(join(tmpdir(), 'bento-tasks-e2e-'))
process.env.BENTO_E2E_CONFIG_DIR = join(root, 'config')
// The task rows come from the daemon. The app starts one when none answers,
// but a debug app looks for a debug daemon, and the sidecar build is release:
// point it there, on its own port, so a daemon already running is left alone.
const daemonBin = resolve('daemon', 'target', 'release', process.platform === 'win32' ? 'bento-daemon.exe' : 'bento-daemon')
if (!process.env.BENTO_DAEMON_BIN && existsSync(daemonBin)) process.env.BENTO_DAEMON_BIN = daemonBin
process.env.BENTO_DAEMON_ADDR ??= '127.0.0.1:7977'
let driverExit = null
const driver = provider === 'external' && !process.env.BENTO_E2E_DRIVER_URL
  ? spawn(process.env.TAURI_DRIVER ?? 'tauri-driver', [], { stdio: 'inherit' }) : null
driver?.once('exit', (code, signal) => { driverExit = { code, signal } })
let appProcess = null
let appExit = null
const repo = join(root, 'repo espacio ñ')
const task = join(root, 'tarea unicode ñ')
const conflict = join(root, 'conflicto espacio ñ')
const remote = join(root, 'remote.git')
let sessionId = ''
let originalLocale
let isolatedProfile = false

const delay = milliseconds => new Promise(resolve => setTimeout(resolve, milliseconds))
// The daemon outlives the app on purpose, so the test stops the one it started.
function stopDaemon() {
  const [host, port] = process.env.BENTO_DAEMON_ADDR.split(':')
  return new Promise(resolve => {
    const socket = connect(Number(port), host, () => socket.end('{"id":"e2e","cmd":"daemon.shutdown"}\n'))
    socket.once('close', resolve)
    socket.once('error', resolve)
    // A plain timer, unlike the socket's, keeps Node waiting for it.
    const timer = setTimeout(() => socket.destroy(), 3000)
    socket.once('close', () => clearTimeout(timer))
  })
}
function startApp() {
  if (provider !== 'embedded') return
  appExit = null
  appProcess = spawn(app, [], { stdio: 'inherit', env: { ...process.env, TAURI_WEBDRIVER_PORT: embeddedPort } })
  appProcess.once('exit', (code, signal) => { appExit = { code, signal } })
}
async function stopApp() {
  if (!appProcess || appProcess.exitCode !== null) { appProcess = null; return }
  const stopped = new Promise(resolve => appProcess.once('exit', resolve))
  appProcess.kill('SIGTERM')
  const stoppedGracefully = await Promise.race([stopped.then(() => true), delay(5000).then(() => false)])
  if (!stoppedGracefully && appProcess.exitCode === null) {
    appProcess.kill('SIGKILL')
    await Promise.race([stopped, delay(2000)])
  }
  appProcess = null
}

const git = (cwd, ...args) => {
  const result = spawnSync('git', ['-C', cwd, ...args], { encoding: 'utf8' })
  if (result.status !== 0) throw new Error(`git ${args.join(' ')}: ${result.stderr}`)
  return result.stdout.trim()
}

function fixture() {
  mkdirSync(repo)
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, 'config', 'user.email', 'e2e@bento.test')
  git(repo, 'config', 'user.name', 'Bento E2E')
  writeFileSync(join(repo, 'shared.txt'), 'base\n')
  git(repo, 'add', '.'); git(repo, 'commit', '-qm', 'base')
  spawnSync('git', ['init', '--bare', '-q', remote])
  git(repo, 'remote', 'add', 'origin', remote)
  git(repo, 'push', '-qu', 'origin', 'main')

  git(repo, 'worktree', 'add', '-qb', 'task/e2e', task)
  writeFileSync(join(task, 'task.txt'), 'first\n'); git(task, 'add', '.'); git(task, 'commit', '-qm', 'task first')
  writeFileSync(join(task, 'task.txt'), 'first\nsecond\n'); git(task, 'commit', '-qam', 'task second')
  writeFileSync(join(task, 'pending.txt'), 'pending from e2e\n')

  git(repo, 'worktree', 'add', '-qb', 'conflict/e2e', conflict)
  writeFileSync(join(conflict, 'shared.txt'), 'task side\n'); git(conflict, 'commit', '-qam', 'conflicting task change')
  writeFileSync(join(repo, 'shared.txt'), 'main side\n'); git(repo, 'commit', '-qam', 'main conflict')
  git(repo, 'push', '-q', 'origin', 'main')
  const rebase = spawnSync('git', ['-C', conflict, 'rebase', 'main'], { encoding: 'utf8' })
  if (rebase.status === 0) throw new Error('The E2E conflict fixture did not conflict.')
}

async function request(path, body, method = body === undefined ? 'GET' : 'POST', timeout = 10000) {
  // AbortSignal.timeout's timer does not keep Node alive: a driver that stops
  // answering ended the run with exit code 13 and no word of which request.
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(new Error(`${method} ${path} got no answer in ${timeout} ms (driver: ${JSON.stringify(driverExit)}, app: ${JSON.stringify(appExit)})`)), timeout)
  try {
    const response = await fetch(`${driverUrl}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: controller.signal,
    })
    const payload = await response.json().catch(() => ({}))
    if (!response.ok || payload.value?.error) throw new Error(`${path}: ${JSON.stringify(payload)}`)
    return payload.value
  } finally {
    clearTimeout(timer)
  }
}

const route = path => `/session/${sessionId}${path}`
const elementKey = 'element-6066-11e4-a52e-4f735466cecf'
async function createSession() {
  const capabilities = provider === 'embedded' ? {} : { 'tauri:options': { application: app } }
  // Windows CI runners start WebView2-based WebDriver slower than Linux/macOS.
  const embeddedTimeout = process.platform === 'win32' ? 60000 : 20000
  const until = Date.now() + (provider === 'external' ? 120000 : embeddedTimeout)
  let lastError

  if (provider === 'external') {
    // Starting tauri-driver and creating a native WebKitGTK session are two
    // separate phases. Wait for the server first, then send one long-lived
    // POST /session: aborting and retrying that POST leaves half-open launches.
    while (Date.now() < until) {
      if (driverExit) {
        throw new Error(`tauri-driver exited before WebDriver became ready (code=${driverExit.code}, signal=${driverExit.signal})`)
      }
      try {
        await request('/status', undefined, 'GET', 2000)
        break
      } catch (error) {
        lastError = error
        await delay(250)
      }
    }
    if (Date.now() >= until) {
      throw new Error(`WebDriver status did not become ready at ${driverUrl}: ${String(lastError)}`)
    }
    const value = await request('/session', { capabilities: { alwaysMatch: capabilities } }, 'POST', 120000)
    sessionId = value.sessionId ?? value.capabilities?.sessionId
    if (!sessionId) throw new Error(`Driver returned no session id: ${JSON.stringify(value)}`)
    return
  }

  while (Date.now() < until) {
    if (appExit) {
      throw new Error(`Bento exited before WebDriver became ready (code=${appExit.code}, signal=${appExit.signal})`)
    }
    if (driverExit) {
      throw new Error(`tauri-driver exited before WebDriver became ready (code=${driverExit.code}, signal=${driverExit.signal})`)
    }
    try {
      const value = await request('/session', { capabilities: { alwaysMatch: capabilities } }, 'POST', 3000)
      sessionId = value.sessionId ?? value.capabilities?.sessionId
      if (!sessionId) throw new Error(`Driver returned no session id: ${JSON.stringify(value)}`)
      return
    } catch (error) {
      lastError = error
      await delay(250)
    }
  }
  throw new Error(`WebDriver did not become ready at ${driverUrl}: ${String(lastError)}`)
}
async function find(using, value) {
  const found = await request(route('/element'), { using, value })
  return found[elementKey]
}
async function findAll(using, value) {
  return (await request(route('/elements'), { using, value })).map(item => item[elementKey])
}
async function waitFor(using, value, timeout = 15000) {
  const until = Date.now() + timeout
  while (Date.now() < until) {
    try { return await find(using, value) } catch { await new Promise(resolve => setTimeout(resolve, 150)) }
  }
  throw new Error(`Timed out waiting for ${using}=${value}`)
}
async function clickWhen(using, value, timeout = 15000) {
  const until = Date.now() + timeout
  let lastError
  while (Date.now() < until) {
    try { await click(await find(using, value)); return } catch (error) { lastError = error; await delay(100) }
  }
  throw new Error(`Timed out clicking ${using}=${value}: ${String(lastError)}`)
}
async function waitUntil(check, description, timeout = 10000) {
  const until = Date.now() + timeout
  while (Date.now() < until) {
    if (await check()) return
    await delay(150)
  }
  throw new Error(`Timed out waiting for ${description}`)
}
const click = id => request(route(`/element/${id}/click`), {})
const type = (id, text) => request(route(`/element/${id}/value`), { text, value: [...text] })
const textOf = id => request(route(`/element/${id}/text`))
const execute = (script, args = []) => request(route('/execute/sync'), { script, args })
const refresh = () => request(route('/refresh'), {})
async function openTasksPanel() {
  await waitFor('css selector', '.session-manager[data-ready="true"]')
  let existing = await findAll('css selector', '[data-testid="tasks-panel"]')
  const restoredUntil = Date.now() + 2000
  while (!existing.length && Date.now() < restoredUntil) {
    await delay(100)
    existing = await findAll('css selector', '[data-testid="tasks-panel"]')
  }
  if (!existing.length) {
    await execute(`window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));`)
    await waitFor('css selector', '.cmdk-input')
    await clickWhen('css selector', '[data-command-id="new-tasks"]')
  }
  return waitFor('css selector', '[data-testid="tasks-panel"]')
}
async function selectRepo(expectedBranch = 'task/e2e') {
  await openTasksPanel()
  // The panel's projects live in the core's store, shared with the CLI.
  await invoke('task_repos_add', { repo })
  // Workspace layout persistence is debounced by Bento; let the newly-created
  // panel reach storage before reloading it.
  await delay(700)
  await refresh()
  await openTasksPanel()
  const selector = expectedBranch ? `[data-testid="tasks-row"][data-branch="${expectedBranch}"]` : '[data-testid="tasks-row"]'
  try {
    await waitFor('css selector', selector)
  } catch (error) {
    const ui = await execute(`const panel = document.querySelector('[data-testid="tasks-panel"]'); return {
      ready: document.querySelector('.session-manager')?.dataset.ready,
      panelId: panel?.dataset.panelId,
      text: panel?.innerText?.slice(0, 1000),
    };`).catch(debugError => ({ debugError: String(debugError) }))
    const backend = await invoke('git_worktree_list', { repo }).catch(debugError => ({ debugError: String(debugError) }))
    const repos = await invoke('task_repos_get', {}).catch(debugError => ({ debugError: String(debugError) }))
    throw new Error(`${String(error)}\nUI: ${JSON.stringify(ui)}\nRepos: ${JSON.stringify(repos)}\nBackend: ${JSON.stringify(backend)}`, { cause: error })
  }
}
async function invoke(command, args) {
  const result = await request(route('/execute/async'), {
    script: `const done = arguments[arguments.length - 1]; window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1]).then(value => done({ value })).catch(error => done({ error: String(error) }));`,
    args: [command, args],
  })
  if (result?.error) throw new Error(`${command}: ${result.error}`)
  return result?.value
}
async function drag(from, to) {
  const a = await request(route(`/element/${from}/rect`))
  const b = await request(route(`/element/${to}/rect`))
  await request(route('/actions'), { actions: [{ type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions: [
    { type: 'pointerMove', duration: 0, x: a.x + 8, y: a.y + a.height / 2, origin: 'viewport' },
    { type: 'pointerDown', button: 0 },
    { type: 'pointerMove', duration: 350, x: b.x + 8, y: b.y + b.height - 2, origin: 'viewport' },
    { type: 'pointerUp', button: 0 },
  ] }] })
  await request(route('/actions'), undefined, 'DELETE')
}

async function run() {
  console.log('E2E: creating disposable Git repositories')
  fixture()
  startApp()
  await createSession()
  await waitUntil(
    async () => await execute('return typeof window.__TAURI_INTERNALS__?.invoke === "function";'),
    'the Tauri invoke bridge',
  )
  const identifier = await invoke('app_identifier', {})
  if (identifier !== 'com.romadev.bento.e2e') {
    throw new Error(`Refusing to run against non-isolated app identifier: ${identifier}. Build with npm run build:e2e:app.`)
  }
  isolatedProfile = true
  await invoke('workspace_reset', {})
  await execute('localStorage.clear(); sessionStorage.clear();')
  await refresh()
  console.log('E2E: opening Tasks panel')
  await selectRepo()

  console.log('E2E: switching locale without interpreting user content')
  // The core's language wins over the page's at start, as the CLI shares it:
  // set it the way the app does, and give the user theirs back at the end.
  originalLocale = await invoke('locale_get', {})
  await invoke('locale_set', { locale: 'en' })
  await execute(`localStorage.setItem('bento.locale', 'en');`)
  await refresh()
  await waitFor('css selector', '.session-manager[data-ready="true"]')
  // Verify the translated command palette while it is actually open. Reading
  // a detached/hidden input after reload is timing-dependent in native
  // WebViews and occasionally observes the previous placeholder.
  await waitUntil(
    async () => await execute(`const palette = document.querySelector('.cmdk');
      if (palette?.classList.contains('hidden')) window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
      return palette?.classList.contains('hidden') === false;`).catch(() => false),
    'the command palette to open',
    30000,
  )
  await waitFor('css selector', '.cmdk-input')
  await waitUntil(
    async () => await execute(`return document.querySelector('.cmdk-input')?.placeholder;`).catch(() => null) === 'Type a command…',
    'the English command-palette locale',
    20000,
  )
  // Toggle through the same global shortcut used to open it, then wait until
  // the overlay can no longer intercept pointer input (important in WebKitGTK).
  await waitUntil(
    async () => await execute(`const palette = document.querySelector('.cmdk');
      if (palette && !palette.classList.contains('hidden')) window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true, bubbles: true }));
      return palette?.classList.contains('hidden') === true;`).catch(() => false),
    'the command palette to close',
    30000,
  )
  await waitFor('css selector', '[data-testid="tasks-row"][data-branch="task/e2e"]')

  // Real commit through the Bento UI.
  console.log('E2E: committing through the UI')
  await clickWhen('css selector', '[data-testid="tasks-row"][data-branch="task/e2e"]', 20000)
  const message = await waitFor('css selector', '[data-testid="tasks-commit-message"]')
  await type(message, 'e2e commit from Bento')
  await clickWhen('css selector', '[data-testid="tasks-commit"]', 20000)
  await waitUntil(() => git(task, 'log', '-1', '--format=%s') === 'e2e commit from Bento', 'Bento UI commit')
  // The Git command completes before the panel finishes rebuilding its detail
  // view. Opening the rebase during that gap is a race on slower Windows CI.
  await waitUntil(
    async () => await execute(`const button = document.querySelector('[data-testid="tasks-commit"]');
      const message = document.querySelector('[data-testid="tasks-commit-message"]');
      return Boolean(button && !button.disabled && button.textContent === 'Commit' && message?.value === '');`).catch(() => false),
    'the commit UI to settle',
    20000,
  )

  // Open the real rebase editor, preview and reorder by pointer actions.
  console.log('E2E: testing interactive rebase drag-and-drop')
  // The row may be replaced by the final post-commit refresh between locating
  // its action button and clicking it. Re-resolve the element on every retry.
  await clickWhen('css selector', '[data-testid="tasks-row"][data-branch="task/e2e"] [data-testid="tasks-actions"]', 20000)
  await clickWhen('xpath', "//*[contains(@class,'context-menu-item') and (contains(.,'Rebase interactivo') or contains(.,'Interactive rebase'))]", 20000)
  let items = []
  try {
    await waitUntil(async () => {
      items = await request(route('/elements'), { using: 'css selector', value: '[data-testid="tasks-rebase-item"]' })
      return items.length >= 2
    }, 'at least two interactive-rebase commits', 20000)
  } catch (error) {
    const backend = await invoke('git_rebase_log', { path: task, base: 'main' }).catch(debugError => ({ error: String(debugError) }))
    const ui = await execute(`return {
      detail: document.querySelector('.tasks-detail')?.innerText?.slice(0, 2000),
      base: document.querySelector('.tasks-base-select')?.value,
      rows: [...document.querySelectorAll('[data-testid="tasks-rebase-item"]')].length,
    };`).catch(debugError => ({ error: String(debugError) }))
    throw new Error(`${String(error)}\nBackend rebase log: ${JSON.stringify(backend)}\nUI: ${JSON.stringify(ui)}`, { cause: error })
  }
  await drag(items[0][elementKey], items[1][elementKey])
  await clickWhen('css selector', '[data-testid="tasks-rebase-preview"]', 20000)
  if (!(await textOf(await find('css selector', '.tasks-rebase-preview'))).match(/Resultado previsto|Expected result|commits/)) throw new Error('Rebase preview was not rendered.')

  // Start a paused edit through the real Tauri invoke bridge, restart Bento,
  // and verify that the panel recovers the active operation.
  console.log('E2E: testing paused-rebase recovery after app restart')
  const commits = git(task, 'rev-list', '--reverse', 'origin/main..HEAD').split('\n')
  await invoke('git_rebase_start', { path: task, base: 'main', plan: commits.map((hash, index) => ({ action: index ? 'pick' : 'edit', hash, newTitle: null })) })
  await request(`/session/${sessionId}`, undefined, 'DELETE')
  sessionId = ''
  if (provider === 'embedded') {
    await stopApp()
    startApp()
  }
  await createSession()
  // The embedded test driver uses an isolated WebView profile on each process,
  // so restore the repository preference before checking the persisted Git state.
  await selectRepo(null)
  await waitFor('xpath', "//*[contains(.,'Continuar rebase') or contains(.,'Continue rebase')]", 20000)
  await invoke('git_rebase_abort', { path: task })

  // Recover and render a genuine conflicted rebase.
  console.log('E2E: resolving a genuine rebase conflict')
  await refresh()
  await waitFor('css selector', '.tasks-conflict-file')
  await clickWhen('css selector', '.tasks-conflict-btn-primary')
  await waitFor('css selector', '[data-testid="tasks-conflict-resolver"]')
  // The resolver shell is rendered before git_read_file finishes and creates
  // the hunk controls. Waiting only for the shell can leave choices[0]
  // undefined on slower macOS runners.
  await clickWhen('css selector', '.tasks-conflict-pick-btn', 20000)
  await waitUntil(
    async () => await execute(`return document.querySelector('[data-testid="tasks-conflict-save"]')?.disabled === false;`).catch(() => false),
    'the resolved conflict to enable saving',
    20000,
  )
  await clickWhen('css selector', '[data-testid="tasks-conflict-save"]', 20000)
  try {
    await waitUntil(() => {
      const lock = git(conflict, 'rev-parse', '--git-path', 'index.lock')
      return git(conflict, 'diff', '--name-only', '--diff-filter=U') === '' && !existsSync(lock)
    }, 'conflict resolution to finish writing the Git index')
  } catch (error) {
    const status = await execute(`return document.querySelector('[data-testid="tasks-conflict-status"]')?.textContent;`).catch(() => null)
    const unmerged = git(conflict, 'diff', '--name-only', '--diff-filter=U')
    throw new Error(`${String(error)}\nConflict resolver status: ${JSON.stringify(status)}\nUnmerged files: ${JSON.stringify(unmerged)}`, { cause: error })
  }
  await invoke('git_rebase_abort', { path: conflict })

  // Create an automatic backup through Bento's backend and verify its UI.
  console.log('E2E: verifying backup recovery UI')
  await invoke('git_reset', { path: task, target: 'HEAD^', mode: 'mixed' })
  const backups = await invoke('git_backup_list', { path: task })
  if (!Array.isArray(backups) || backups.length === 0) throw new Error(`git_reset created no history backup: ${JSON.stringify(backups)}`)
  await refresh()
  await waitFor('css selector', '[data-testid="tasks-row"][data-branch="task/e2e"]')
  await clickWhen('css selector', '[data-testid="tasks-row"][data-branch="task/e2e"] [data-testid="tasks-actions"]', 20000)
  await waitFor('css selector', '[data-testid="tasks-backups-action"]', 20000)
  // The embedded Windows driver can acknowledge a native menu click while
  // closing the transient menu before its click handler runs. Dispatching the
  // DOM click while the item is known to be present exercises the same handler
  // without depending on platform-specific pointer emulation.
  const backupActionActivated = await execute(`const item = document.querySelector('[data-testid="tasks-backups-action"]'); if (!item) return false; item.click(); return true;`)
  if (!backupActionActivated) throw new Error('Backup history action disappeared before activation')
  try {
    await waitFor('css selector', '[data-testid="tasks-backup-history"]', 30000)
  } catch (error) {
    const detail = await execute(`return document.querySelector('.tasks-detail')?.innerText?.slice(0, 3000);`).catch(() => null)
    throw new Error(`${String(error)}\nBackups returned by backend: ${JSON.stringify(backups)}\nTasks detail: ${JSON.stringify(detail)}`, { cause: error })
  }
  console.log('Bento task-panel E2E passed: commit, drag/drop, restart recovery, conflict resolver and backups.')
}

async function captureFailure(error) {
  const directory = resolve('artifacts', 'e2e')
  mkdirSync(directory, { recursive: true })
  const diagnostic = { platform: process.platform, provider, driverUrl, app, appExit, driverExit, error: String(error), stack: error?.stack }
  if (sessionId) {
    diagnostic.ui = await execute(`return {
      title: document.title,
      body: document.body?.innerText?.slice(0, 5000),
      url: location.href,
    };`).catch(captureError => ({ error: String(captureError) }))
    const screenshot = await request(route('/screenshot')).catch(() => null)
    if (typeof screenshot === 'string') writeFileSync(join(directory, `${process.platform}-failure.png`), Buffer.from(screenshot, 'base64'))
  }
  writeFileSync(join(directory, `${process.platform}-failure.json`), `${JSON.stringify(diagnostic, null, 2)}\n`)
}

try { await run() } catch (error) {
  await captureFailure(error).catch(captureError => console.error('Could not capture E2E diagnostics:', captureError))
  throw error
} finally {
  // The store is the user's own outside CI: take the test repo back out.
  if (sessionId) await invoke('task_repos_remove', { repo }).catch(() => {})
  if (sessionId && isolatedProfile) await invoke('workspace_reset', {}).catch(() => {})
  if (sessionId && isolatedProfile) await execute('localStorage.clear(); sessionStorage.clear();').catch(() => {})
  if (sessionId && typeof originalLocale === 'string') await invoke('locale_set', { locale: originalLocale }).catch(() => {})
  if (sessionId) await request(`/session/${sessionId}`, undefined, 'DELETE', 5000).catch(() => {})
  driver?.kill('SIGTERM')
  await stopApp()
  await stopDaemon()
  // On Windows, file handles held by git subprocesses may still be open briefly
  // after the app exits, causing EBUSY. Retry a few times with a short delay.
  for (let attempt = 0; attempt < 5; attempt++) {
    try { rmSync(root, { recursive: true, force: true }); break }
    catch (e) {
      const isRetryable = e.code === 'EBUSY' || e.code === 'EPERM'
      if (!isRetryable || attempt === 4) { console.error('cleanup failed:', e.message); break }
      await delay(500)
    }
  }
}
