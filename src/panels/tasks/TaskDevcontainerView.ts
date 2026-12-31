import { invoke } from '@tauri-apps/api/core'
import { confirm as askConfirm } from '@tauri-apps/plugin-dialog'
import type { Container } from '../../core/docker/containers'
import type { Worktree } from '../../core/git/worktree'
import type { DetailLifecycle } from '../docker/containerDetail'
import { taskContainerList } from './taskContainerList'
import { ownNamesNote } from './taskPageChecks'
import type { IsolateResult } from '../../generated/bindings/IsolateResult'
import type { RecipePreview } from '../../generated/bindings/RecipePreview'
import type { RecipeWarning } from '../../generated/bindings/RecipeWarning'
import type { PreparedDevcontainer } from '../../generated/bindings/PreparedDevcontainer'
import type { DockerError } from '../../generated/bindings/DockerError'
import type { Started } from '../../generated/bindings/Started'
import { taskT } from './i18n'
import { taskUrlList } from './taskUrlList'
import { iconButton, note } from './tasksPanelHelpers'

// What the core answers when VS Code's Dev Containers extension is missing.
const NO_CLI: DockerError = 'no-devcontainer-cli'
// How much of a container id is shown, as Docker shows it.
const CONTAINER_ID_SHOWN = 12

function warningText(warning: RecipeWarning): string {
  switch (warning.kind) {
    case 'multipleDevcontainers': return taskT('multipleDevcontainersWarning')
    case 'postcreateNotExecutable': return taskT('postcreateExecutableWarning', { path: warning.path })
    case 'invalidComposeOverride': return taskT('invalidOverrideWarning', { path: warning.path })
    case 'other': return taskT('recipeWarning', { warning: warning.message })
  }
}

// What the preview says of the recipe: where Bento looked when it is
// missing at a configured path, else what it found.
function recipeSummary(preview: RecipePreview, projectKey: string): HTMLElement {
  const isMissingAtConfiguredPath = !preview.recipeExists && Boolean(preview.recipeDir)
  if (isMissingAtConfiguredPath) return note(taskT('recipeMissingAt', { project: projectKey, path: preview.recipeDir ?? '' }), 'db-detail-error')
  if (!preview.recipeExists) return note(taskT('recipeMissingGeneric', { project: projectKey }), 'db-detail-hint')
  return note(taskT('recipePreviewSummary', { project: projectKey, count: preview.files.length }), 'db-detail-hint')
}

export interface TaskDevcontainerDeps {
  showDetail: (...nodes: HTMLElement[]) => void
  resetDetail: () => void
  setLifecycle: (lifecycle: DetailLifecycle) => void
  openLogs: (container: Container, shortName: string, goBack: () => void) => void
  openTerminal: (container: Container, shortName: string, goBack: () => void) => void
}

export function buildTaskDevcontainerView(deps: TaskDevcontainerDeps) {
  const showDevcontainer = (result: IsolateResult, worktree: Worktree, onReapply?: () => void): void => {
    deps.resetDetail()
    const wrap = document.createElement('div')
    wrap.className = 'tasks-docker-detail'
    wrap.appendChild(note(result.subnet ? taskT('devcontainerReady', { subnet: result.subnet }) : taskT('devcontainerReadyNoSubnet'), 'db-detail-hint'))
    wrap.appendChild(note(taskT('openInVscodeHint'), 'db-detail-hint'))
    const controls = document.createElement('div')
    controls.className = 'tasks-compose-controls'
    const status = Object.assign(document.createElement('span'), { className: 'tasks-compose-status' })
    const back = (): void => showDevcontainer(result, worktree, onReapply)
    const containers = taskContainerList({
      worktree,
      openLogs: (container, shortName) => deps.openLogs(container, shortName, back),
      openTerminal: (container, shortName) => deps.openTerminal(container, shortName, back),
      setLifecycle: deps.setLifecycle,
    })
    const pending = note('', 'db-detail-error')
    const readPending = async (): Promise<void> => {
      const services = await invoke<string[]>('devcontainer_pending', { worktreePath: worktree.path }).catch(() => [] as string[])
      pending.textContent = services.length ? taskT('devcontainerPending', { services: services.join(', ') }) : ''
      pending.hidden = !services.length
    }
    void readPending()
    const start = iconButton('play', taskT('startDevcontainer'), async () => {
      start.disabled = true
      status.textContent = taskT('starting')
      try {
        const started = await invoke<Started>('devcontainer_up', { worktreePath: worktree.path })
        status.textContent = taskT('devcontainerStarted', { container: started.containerId.slice(0, CONTAINER_ID_SHOWN) })
      } catch (error) {
        status.textContent = String(error) === NO_CLI ? taskT('noDevcontainerCli') : String(error)
      }
      start.disabled = false
      void readPending()
      void containers.refresh()
    })
    controls.appendChild(start)
    controls.appendChild(iconButton('code', taskT('openEditor'), () => { invoke('open_in_editor', { path: worktree.path }).catch(console.error) }))
    if (onReapply) controls.appendChild(iconButton('refresh', taskT('reapplyRecipe'), onReapply))
    if (result.recipe?.recipeDir) {
      controls.appendChild(iconButton('folder', taskT('openRecipeFolder'), () => {
        invoke('open_in_editor', { path: result.recipe!.recipeDir }).catch(console.error)
      }))
    }
    controls.appendChild(status)
    wrap.appendChild(controls)
    wrap.appendChild(pending)
    if (result.recipe) {
      const recipe = document.createElement('div')
      recipe.className = 'tasks-recipe-result'
      recipe.append(
        note(taskT('recipeAppliedSummary', {
          project: result.recipe.projectKey,
          applied: result.recipe.applied.length,
          skipped: result.recipe.skipped.length,
          errors: result.recipe.errors.length,
        }), result.recipe.errors.length ? 'db-detail-error' : 'db-detail-hint'),
        note(taskT('recipeAppliedAt', {
          date: new Date(result.recipe.appliedAt * 1000).toLocaleString(),
          devcontainer: result.recipe.devcontainerDir,
        }), 'db-detail-hint'),
      )
      if (result.recipe.applied.length) recipe.appendChild(note(`${taskT('recipeAppliedFiles')}: ${result.recipe.applied.join(', ')}`))
      if (result.recipe.skipped.length) recipe.appendChild(note(`${taskT('recipeSkippedFiles')}: ${result.recipe.skipped.join(', ')}`))
      for (const error of result.recipe.errors) recipe.appendChild(note(error, 'db-detail-error'))
      wrap.appendChild(recipe)
    }
    if (result.urls.length) wrap.appendChild(taskUrlList(result.urls, worktree))
    wrap.appendChild(ownNamesNote(worktree))
    wrap.appendChild(containers.element)
    deps.showDetail(wrap)
  }

  const prepareDevcontainer = async (
    worktree: Worktree,
    recipesDir: string | undefined,
    projectKey: string,
    preferredDevcontainerDir?: string,
    onDevcontainerSelected?: (path: string) => void,
  ): Promise<boolean> => {
    deps.resetDetail()
    try {
      const preview = await invoke<RecipePreview>('devcontainer_recipe_preview', {
        worktreePath: worktree.path,
        recipesDir: recipesDir || null,
        projectKey,
      })
      if (!preview.devcontainerDirs.length) return false

      const wrap = document.createElement('div')
      wrap.className = 'tasks-recipe-preview'
      wrap.appendChild(Object.assign(document.createElement('h3'), { textContent: taskT('recipePreview') }))
      // With a recipes directory configured, a missing recipe is almost always a
      // wrong path, not a project without one — show where Bento looked.
      wrap.appendChild(recipeSummary(preview, projectKey))

      const selected = document.createElement('select')
      selected.className = 'tasks-settings-input'
      for (const path of preview.devcontainerDirs) {
        selected.appendChild(Object.assign(document.createElement('option'), {
          value: path,
          textContent: path,
          selected: path === preferredDevcontainerDir,
        }))
      }
      if (preview.devcontainerDirs.length > 1) {
        const label = Object.assign(document.createElement('label'), {
          className: 'tasks-settings-label', textContent: taskT('chooseDevcontainer'),
        })
        label.appendChild(selected)
        wrap.appendChild(label)
      }

      const files = document.createElement('div')
      files.className = 'tasks-recipe-files'
      for (const file of preview.files) {
        const row = document.createElement('div')
        row.className = `tasks-recipe-file tasks-recipe-file--${file.action}`
        row.append(
          Object.assign(document.createElement('code'), { textContent: file.path }),
          Object.assign(document.createElement('span'), { textContent: taskT(`recipeAction_${file.action}`) }),
        )
        files.appendChild(row)
      }
      if (preview.files.length) wrap.appendChild(files)
      for (const warning of preview.warnings) wrap.appendChild(note(warningText(warning), 'db-detail-error'))

      const status = note('')
      const controls = document.createElement('div')
      controls.className = 'tasks-compose-controls'
      const apply = iconButton('play', taskT('applyRecipe'), () => {
        void (async () => {
          if (preview.overwrites && !await askConfirm(
            taskT('confirmRecipeOverwrite', { count: preview.overwrites }),
            { title: taskT('applyRecipe'), kind: 'warning' },
          )) return
          let allowTracked = false
          if (preview.trackedOverwrites) {
            allowTracked = await askConfirm(
              taskT('confirmTrackedOverwrite', { count: preview.trackedOverwrites }),
              { title: taskT('trackedFiles'), kind: 'warning' },
            )
            if (!allowTracked) return
          }
          apply.disabled = true
          status.textContent = taskT('applyingRecipe')
          const devcontainerDir = selected.value
          try {
            const result = await invoke<IsolateResult>('devcontainer_isolate', {
              worktreePath: worktree.path,
              recipesDir: recipesDir || null,
              projectKey,
              devcontainerDir,
              allowTracked,
            })
            onDevcontainerSelected?.(devcontainerDir)
            showDevcontainer(result, worktree, () => {
              void prepareDevcontainer(worktree, recipesDir, projectKey, devcontainerDir, onDevcontainerSelected)
            })
          } catch (error) {
            apply.disabled = false
            status.className = 'db-detail-error'
            status.textContent = String(error)
          }
        })()
      })
      controls.append(apply, status)
      wrap.appendChild(controls)
      deps.showDetail(wrap)
      return true
    } catch (error) {
      const message = String(error)
      if (message === 'no-devcontainer') return false
      deps.showDetail(note(message, 'db-detail-error'))
      return true
    }
  }

  // Cheap re-display of a prepared task's URLs (reads .devcontainer/.env, no isolate).
  // Returns false when the task isn't a prepared devcontainer.
  // A prepared devcontainer shows its pages; the core says whether the
  // worktree has one (`bento_review::devcontainer_env::prepared`).
  const showDevcontainerUrls = async (worktree: Worktree, devcontainerDir?: string, shouldShow = () => true): Promise<boolean> => {
    const prepared = await invoke<PreparedDevcontainer | null>('devcontainer_prepared', {
      worktreePath: worktree.path,
      devcontainerDir: devcontainerDir || null,
    }).catch(() => null)
    if (!prepared) return false
    if (!shouldShow()) return true
    showDevcontainer({ stack: '', subnet: '', urls: prepared.urls, sharedHost: [], recipe: prepared.recipe }, worktree)
    return true
  }

  return { showDevcontainer, prepareDevcontainer, showDevcontainerUrls }
}
