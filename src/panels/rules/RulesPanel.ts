import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import { icon } from '../../ui/helpers/icons'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'

// The rules Bento writes into every task's and review's worktree for its agents
// (Claude Code, OpenCode, Codex…), as a tree: the global ones — the user's own,
// for every project — and every project with all of its own, each chosen for
// its tasks, its reviews or both, in order. What the tree holds and every rule
// about it live in `bento_review::rules` (`rules_tree`): this only paints.

type Kind = 'task' | 'review'
interface Choice { name: string; position: number | null }
interface ProjectRules { path: string; name: string; rules: string[]; task: Choice[]; review: Choice[] }
interface Tree { global: string[]; projects: ProjectRules[]; current: string | null }
interface OpenApplied { count: number; codexOverLimit: boolean }
// `folder` null: the global rules.
interface RuleRef { folder: string | null; name: string }

const NAME_PATTERN = /^[A-Za-z0-9_-]{1,64}$/
const SAVE_DELAY_MS = 600
const OPEN_KEY = 'bento.rules.open'
const EMPTY: Tree = { global: [], projects: [], current: null }

export function createRulesPanel(projectPath?: string) {
  const root = document.createElement('div')
  root.className = 'notes-panel rules-panel'

  const cs = createCollapsibleSidebar({
    storageKey: 'bento.rules.sidebar',
    title: i18nT('rules.title'),
    defaultWidth: 260,
    minWidth: 180,
    minRemaining: 360,
    container: root,
  })
  const side = document.createElement('div')
  side.className = 'notes-list rules-side'
  cs.list.append(side)

  const main = document.createElement('div')
  main.className = 'notes-main'
  const header = document.createElement('div')
  header.className = 'notes-header'
  const title = document.createElement('span')
  title.className = 'notes-title'
  const status = document.createElement('span')
  status.className = 'notes-save-status hidden'
  header.append(title, status)
  const body = document.createElement('textarea')
  body.className = 'notes-textarea'
  body.placeholder = i18nT('rules.placeholder')
  body.disabled = true
  main.append(header, body)
  root.append(cs.element, cs.resizer, main)

  let tree: Tree = EMPTY
  let selected: RuleRef | null = null
  let saveTimer: number | undefined
  // The projects shown open; the session's opens by itself the first time.
  const opened = new Set<string>(JSON.parse(localStorage.getItem(OPEN_KEY) ?? '[]') as string[])
  let openedCurrent = false

  const isSelected = (folder: string | null, name: string) => selected?.folder === folder && selected.name === name

  const showStatus = (text: string, isError = false) => {
    status.textContent = text
    status.classList.toggle('hidden', !text)
    status.classList.toggle('rules-error', isError)
  }

  const addButton = (folder: string | null) => {
    const add = document.createElement('button')
    add.className = 'notes-add'
    add.title = i18nT('rules.newRule')
    add.innerHTML = icon('plus')
    add.addEventListener('click', event => { event.stopPropagation(); void createRule(folder) })
    return add
  }

  const ruleItem = (folder: string | null, name: string) => {
    const item = document.createElement('div')
    item.className = 'notes-item' + (isSelected(folder, name) ? ' active' : '')
    const label = document.createElement('span')
    label.className = 'notes-item-title'
    label.textContent = name
    const del = document.createElement('span')
    del.className = 'notes-item-del'
    del.title = i18nT('rules.delete')
    del.innerHTML = icon('trash')
    del.addEventListener('click', event => { event.stopPropagation(); void removeRule({ folder, name }) })
    item.append(label, del)
    item.addEventListener('click', () => { void open({ folder, name }) })
    return item
  }

  const emptyNote = (text: string) => {
    const empty = document.createElement('div')
    empty.className = 'rules-empty'
    empty.textContent = text
    return empty
  }

  // The project's rules for a kind as the core ordered them: chosen first, numbered.
  const setSection = (project: ProjectRules, kind: Kind) => {
    const section = document.createElement('div')
    section.className = 'rules-set'
    const heading = document.createElement('div')
    heading.className = 'rules-set-title'
    heading.textContent = i18nT(kind === 'task' ? 'rules.forTasks' : 'rules.forReviews')
    section.append(heading)
    for (const { name, position } of project[kind]) {
      // The box turns the rule on or off for this kind; the name opens it.
      const row = document.createElement('div')
      row.className = 'rules-set-row'
      const check = document.createElement('input')
      check.type = 'checkbox'
      check.checked = position !== null
      check.title = i18nT(kind === 'task' ? 'rules.useForTasks' : 'rules.useForReviews')
      check.addEventListener('change', () => { void choose(project.path, kind, name, check.checked) })
      const text = document.createElement('span')
      text.className = 'rules-set-name' + (isSelected(project.path, name) ? ' active' : '')
      text.textContent = position !== null ? `${position}. ${name}` : name
      text.title = i18nT('rules.openRule')
      text.addEventListener('click', () => { void open({ folder: project.path, name }) })
      row.append(check, text)
      section.append(row)
    }
    return section
  }

  const projectNode = (project: ProjectRules) => {
    const node = document.createElement('div')
    node.className = 'rules-node'
    const isOpen = opened.has(project.path)
    const row = document.createElement('div')
    row.className = 'rules-group rules-node-head' + (project.path === tree.current ? ' current' : '')
    row.title = project.path
    const chevron = document.createElement('span')
    chevron.className = 'rules-chevron' + (isOpen ? ' open' : '')
    chevron.innerHTML = icon('chevron')
    const label = document.createElement('span')
    label.className = 'rules-node-name'
    label.textContent = `${project.name} (${project.rules.length})`
    row.append(chevron, label, addButton(project.path))
    row.addEventListener('click', () => { toggle(project.path) })
    node.append(row)
    if (!isOpen) return node

    const content = document.createElement('div')
    content.className = 'rules-node-body'
    if (!project.rules.length) content.append(emptyNote(i18nT('rules.projectEmpty')))
    for (const name of project.rules) content.append(ruleItem(project.path, name))
    if (project.rules.length) {
      const sets = document.createElement('div')
      sets.className = 'rules-project'
      sets.append(setSection(project, 'task'), setSection(project, 'review'))
      const resync = document.createElement('button')
      resync.className = 'rules-resync'
      resync.textContent = i18nT('rules.applyToOpenTasks')
      resync.addEventListener('click', () => { void applyToOpenTasks(project.path) })
      sets.append(resync)
      content.append(sets)
    }
    node.append(content)
    return node
  }

  const render = () => {
    side.replaceChildren()
    const globalHead = document.createElement('div')
    globalHead.className = 'rules-group'
    const globalLabel = document.createElement('span')
    globalLabel.textContent = i18nT('rules.global')
    globalHead.append(globalLabel, addButton(null))
    side.append(globalHead)
    if (!tree.global.length) side.append(emptyNote(i18nT('rules.globalEmpty')))
    for (const name of tree.global) side.append(ruleItem(null, name))

    const projectsHead = document.createElement('div')
    projectsHead.className = 'rules-group'
    projectsHead.textContent = i18nT('rules.projects')
    side.append(projectsHead)
    if (!tree.projects.length) side.append(emptyNote(i18nT('rules.noProjects')))
    for (const project of tree.projects) side.append(projectNode(project))
  }

  const saveOpened = () => localStorage.setItem(OPEN_KEY, JSON.stringify([...opened]))

  const toggle = (path: string) => {
    if (opened.has(path)) opened.delete(path)
    else opened.add(path)
    saveOpened()
    render()
  }

  const projectName = (path: string) => tree.projects.find(project => project.path === path)?.name ?? path

  const choose = async (path: string, kind: Kind, name: string, chosen: boolean) => {
    try {
      await invoke('rules_choose', { folder: path, kind, name, chosen })
      showStatus('')
    } catch (error) {
      showStatus(String(error), true)
    }
    await reload()
  }

  const applyToOpenTasks = async (path: string) => {
    try {
      const result = await invoke<OpenApplied>('rules_apply_open', { folder: path })
      showStatus(i18nT('rules.applied', { count: result.count }) + (result.codexOverLimit ? ` · ${i18nT('rules.codexOverLimit')}` : ''), result.codexOverLimit)
    } catch (error) {
      showStatus(String(error), true)
    }
  }

  const flush = async () => {
    window.clearTimeout(saveTimer)
    saveTimer = undefined
    if (!selected) return
    try {
      await invoke('rules_save', { folder: selected.folder, name: selected.name, content: body.value })
      showStatus('')
    } catch (error) {
      showStatus(i18nT('rules.saveFailed') + `: ${error}`, true)
    }
  }

  const open = async (rule: RuleRef) => {
    await flush()
    try {
      const content = await invoke<string>('rules_get', { folder: rule.folder, name: rule.name })
      selected = rule
      title.textContent = `${rule.name} · ${rule.folder ? projectName(rule.folder) : i18nT('rules.global')}`
      body.value = content
      body.disabled = false
      showStatus('')
    } catch (error) {
      showStatus(String(error), true)
    }
    render()
  }

  const removeRule = async (rule: RuleRef) => {
    if (!window.confirm(i18nT('rules.confirmDelete', { name: rule.name }))) return
    try {
      await invoke('rules_delete', { folder: rule.folder, name: rule.name })
    } catch (error) {
      showStatus(String(error), true)
      return
    }
    if (selected && isSelected(rule.folder, rule.name)) {
      selected = null
      title.textContent = ''
      body.value = ''
      body.disabled = true
    }
    await reload()
  }

  const createRule = async (folder: string | null) => {
    const name = window.prompt(i18nT('rules.namePrompt'))?.trim()
    if (!name) return
    if (!NAME_PATTERN.test(name)) {
      showStatus(i18nT('rules.invalidName'), true)
      return
    }
    const existing = folder ? tree.projects.find(project => project.path === folder)?.rules ?? [] : tree.global
    if (!existing.includes(name)) {
      try {
        await invoke('rules_save', { folder, name, content: '' })
      } catch (error) {
        showStatus(String(error), true)
        return
      }
    }
    if (folder) {
      opened.add(folder)
      saveOpened()
    }
    await reload()
    await open({ folder, name })
    body.focus()
  }

  const reload = async () => {
    tree = await invoke<Tree>('rules_tree', { folder: projectPath ?? null }).catch(() => EMPTY)
    if (tree.current && !openedCurrent) {
      openedCurrent = true
      opened.add(tree.current)
    }
    render()
  }

  body.addEventListener('input', () => {
    window.clearTimeout(saveTimer)
    saveTimer = window.setTimeout(() => { void flush() }, SAVE_DELAY_MS)
  })
  body.addEventListener('blur', () => { void flush() })

  void reload()

  return {
    element: root,
    focus: () => body.focus(),
    dispose: () => { void flush() },
  }
}
