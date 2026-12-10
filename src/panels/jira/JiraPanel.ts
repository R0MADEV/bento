import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import { showIssueDetail as showIssueDetailView, type JiraIssueDrawerDeps } from './jiraIssueDrawer'
import { statusCategoryClass } from '../../core/jira/board'
import { note, mkBtn, detailHeader, field } from './jiraWidgets'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import {
  assigneesOf, boardView, choose, chosenBoard, createJiraClient, openingAccount, MY_OPEN_ISSUES,
  type AgileBoard, type AgileColumn, type BoardLane, type JiraAccount, type JiraIssue, type NewIssue,
} from './jiraClient'
import { buildJiraAccountForm } from './jiraAccountForm'
import { buildJiraAccountsList } from './jiraAccountsList'
import { buildJiraCards } from './jiraCards'


export function createJiraPanel(): { element: HTMLElement } {
  let accounts: JiraAccount[] = []
  let activeAccount: JiraAccount | null = null

  // ---- collapsible sidebar (accounts) + detail (issues board/list) ----
  const root = document.createElement('div')
  root.className = 'jira-panel'

  const addBtn = mkBtn('plus', i18nT('jira.addAccount'), () => showConfig())

  const cs = createCollapsibleSidebar({
    storageKey: 'bento.jira.sidebar',
    title: i18nT('jira.panelTitle'),
    defaultWidth: 220,
    minWidth: 180,
    minRemaining: 420,
    container: root,
  })
  cs.actions.append(addBtn)

  const detailPane = document.createElement('div')
  detailPane.className = 'jira-detail-pane'
  root.append(cs.element, cs.resizer, detailPane)

  let selectedAccountId = ''

  // Highlight only (no reload) — mirrors the old md.select().
  const highlightAccount = (id: string): void => { selectedAccountId = id; renderAccounts() }


  const removeAccount = async (account: JiraAccount): Promise<void> => {
    await invoke('jira_account_delete', { id: account.id }).catch(() => {})
    await loadAccounts()
  }

  const renderAccounts = buildJiraAccountsList({
    list: cs.list,
    accounts: () => accounts,
    selectedAccountId: () => selectedAccountId,
    selectAccount: acc => { void openAccount(acc) },
    editAccount: acc => showConfig(acc),
    removeAccount: acc => { void removeAccount(acc) },
  })

  const loadAccounts = async (): Promise<void> => {
    accounts = await invoke<JiraAccount[]>('jira_accounts_get').catch(() => [] as JiraAccount[])
    renderAccounts()
    if (!accounts.length) {
      showHint(i18nT('jira.noAccounts'))
    } else if (!activeAccount || !accounts.find(a => a.id === activeAccount!.id)) {
      showHint('Selecciona una cuenta.')
    }
  }

  const jira = createJiraClient(() => activeAccount?.id ?? null)
  const { searchIssues } = jira

  const showDetail = (...nodes: HTMLElement[]): void => { detailPane.replaceChildren(...nodes) }

  const showHint = (text: string): void => showDetail(note(text, 'jira-detail-hint'))

  // ---- config form (shown in detail pane) ----
  const showConfig = buildJiraAccountForm({
    showDetail,
    saveAccount: async ({ site, email, token }) => {
      const acc = await invoke<JiraAccount>('jira_account_set', { site, email, token })
      await loadAccounts()
      activeAccount = acc
      highlightAccount(acc.id)
      showIssues()
    },
  })

  // ---- shared helpers ----

  let viewMode: 'list' | 'board' = 'board'
  // The query shown; none is the account's open issues (the core's search).
  let lastJql: string | null = MY_OPEN_ISSUES
  let cachedIssues: JiraIssue[] = []
  let agileBoards: AgileBoard[] = []
  let selectedBoardId: number | null = null
  let chosen: AgileBoard | null = null

  /** The account in use, on the board it was showing in any client, or on its open issues. */
  const openAccount = async (acc: JiraAccount): Promise<void> => {
    activeAccount = acc
    highlightAccount(acc.id)
    // The boards searched belong to the account they were read for.
    agileBoards = []
    const board = await chosenBoard(acc.id).catch(() => null)
    // Another account opened meanwhile: this answer is not about it.
    if (activeAccount !== acc) return
    chosen = board
    selectedBoardId = chosen?.id ?? null
    viewMode = chosen ? 'board' : 'list'
    showIssues(chosen ? lastJql : MY_OPEN_ISSUES)
    keepChoice()
  }

  /** What is shown now, kept for every client: a board, or (the list) the open issues. */
  const keepChoice = (): void => {
    if (!activeAccount) return
    const board = viewMode === 'board' ? chosen : null
    void choose(activeAccount.id, board).catch(() => {})
  }
  let agileColumns: AgileColumn[] = []

  const { fetchAgileBoards, fetchBoardColumns, fetchBoardIssues } = jira

  // ---- issue list / board ----
  const showIssues = (jql: string | null = lastJql): void => {
    lastJql = jql
    if (!activeAccount) return

    const content = document.createElement('div')
    content.className = 'jira-view-content'

    const toggleBtn = mkBtn(
      viewMode === 'list' ? 'kanban' : 'list',
      viewMode === 'list' ? i18nT('jira.boardView') : i18nT('jira.listView'),
      () => { viewMode = viewMode === 'list' ? 'board' : 'list'; keepChoice(); showIssues(search.value) },
    )

    // Board search input with live suggestions — only shown in board mode
    const boardWrap = document.createElement('div')
    boardWrap.className = 'jira-board-search-wrap'
    const boardInput = document.createElement('input')
    boardInput.className = 'jira-board-select'
    boardInput.placeholder = i18nT('jira.searchBoard')
    const boardDropdown = document.createElement('div')
    boardDropdown.className = 'jira-board-dropdown'
    boardWrap.append(boardInput, boardDropdown)

    const search = document.createElement('input')
    search.className = 'jira-search'
    search.value = jql ?? ''
    search.placeholder = i18nT('jira.jqlPlaceholder')

    const headerEl = detailHeader(
      activeAccount.id,
      mkBtn('plus', i18nT('jira.newIssue'), () => showCreate()),
      mkBtn('refresh', i18nT('jira.reloadBoard'), () => load()),
      toggleBtn,
      mkBtn('settings', i18nT('jira.editAccount'), () => showConfig(activeAccount!)),
    )

    const renderContent = (issues: JiraIssue[]): void => {
      cachedIssues = issues
      content.replaceChildren()
      if (viewMode === 'board') {
        void renderBoard(issues, content)
      } else {
        renderList(issues, content)
      }
    }

    const loadBoard = async (boardId: number): Promise<void> => {
      activeAssigneeId = ''
      content.replaceChildren(note(i18nT('jira.loadingBoard')))
      try {
        agileColumns = await fetchBoardColumns(boardId)
        renderContent(await fetchBoardIssues(boardId))
      } catch (e) {
        content.replaceChildren(note(String(e), 'jira-error'))
      }
    }

    const loadList = async (q: string | null): Promise<void> => {
      content.replaceChildren(note(i18nT('common.loading')))
      try {
        renderContent(await searchIssues(q))
      } catch (e) {
        content.replaceChildren(note(String(e), 'jira-error'))
      }
    }

    const load = (): void => {
      if (viewMode === 'board' && selectedBoardId) loadBoard(selectedBoardId)
      else loadList(search.value)
    }

    // Board search with live suggestions
    const renderBoardDropdown = (boards: AgileBoard[]): void => {
      boardDropdown.replaceChildren()
      const q = boardInput.value.trim().toLowerCase()
      const visible = q ? boards.filter(b => b.name.toLowerCase().includes(q)) : boards
      if (!visible.length) { boardDropdown.classList.remove('open'); return }
      for (const b of visible) {
        const item = document.createElement('button')
        item.className = b.id === selectedBoardId ? 'jira-board-option active' : 'jira-board-option'
        item.textContent = b.name
        item.addEventListener('click', () => {
          selectedBoardId = b.id
          chosen = b
          keepChoice()
          boardInput.value = b.name
          boardDropdown.classList.remove('open')
          loadBoard(b.id)
        })
        boardDropdown.append(item)
      }
      boardDropdown.classList.add('open')
    }

    const initBoardSearch = async (): Promise<void> => {
      boardInput.placeholder = i18nT('jira.loadingBoards')
      if (!agileBoards.length) {
        agileBoards = await fetchAgileBoards().catch(() => [])
      }
      boardInput.placeholder = i18nT('jira.searchBoard')
      const current = agileBoards.find(b => b.id === selectedBoardId)
      if (current) boardInput.value = current.name

      let searchTimer: ReturnType<typeof setTimeout>
      boardInput.addEventListener('input', () => {
        clearTimeout(searchTimer)
        searchTimer = setTimeout(async () => {
          const q = boardInput.value.trim()
          if (q.length >= 2) {
            const fresh = await fetchAgileBoards(q).catch(() => [] as AgileBoard[])
            agileBoards = [...new Map([...agileBoards, ...fresh].map(b => [b.id, b])).values()]
          }
          renderBoardDropdown(agileBoards)
        }, 250)
      })
      boardInput.addEventListener('focus', () => renderBoardDropdown(agileBoards))
      boardInput.addEventListener('blur', () => setTimeout(() => boardDropdown.classList.remove('open'), 150))

      if (selectedBoardId) loadBoard(selectedBoardId)
      else content.replaceChildren(note(i18nT('jira.pickABoard')))
    }

    search.addEventListener('keydown', e => { if (e.key === 'Enter') loadList(search.value) })

    if (viewMode === 'board') {
      showDetail(headerEl, boardWrap, content)
      initBoardSearch()
    } else {
      showDetail(headerEl, search, content)
      loadList(jql)
    }
  }

  const renderList = (issues: JiraIssue[], container: HTMLElement): void => {
    if (!issues.length) { container.append(note(i18nT('jira.noResults'))); return }
    const list = document.createElement('div')
    list.className = 'jira-list'
    issues.forEach(it => {
      const row = document.createElement('button')
      row.className = 'jira-issue'
      row.innerHTML =
        `<span class="jira-key">${it.key}</span>` +
        `<span class="jira-summary"></span>` +
        `<span class="jira-status ${statusCategoryClass(it.statusCategory)}">${it.status}</span>`
      row.querySelector('.jira-summary')!.textContent = it.summary
      row.addEventListener('click', () => showIssueDetail(it))
      list.appendChild(row)
    })
    container.append(list)
  }

  // ---- board view ----
  let activeAssigneeId = ''   // '' = show all

  // A board without columns has the three category lanes, named here.
  const laneTitle = (lane: BoardLane): string => {
    if (lane.category === 'todo') return i18nT('jira.laneTodo')
    if (lane.category === 'inProgress') return i18nT('jira.laneInProgress')
    if (lane.category === 'done') return i18nT('jira.laneDone')
    return lane.name
  }

  const renderBoard = async (issues: JiraIssue[], container: HTMLElement): Promise<void> => {
    const [assignees, lanes] = await Promise.all([
      assigneesOf(issues),
      boardView(issues, agileColumns, activeAssigneeId),
    ]).catch(e => { container.replaceChildren(note(String(e), 'jira-error')); return [[], null] as const })
    if (!lanes) return

    const wrap = document.createElement('div')
    wrap.className = 'jira-board-wrap'

    // Assignee filter bar — unique users with tasks on this board
    if (assignees.length > 1) {
      const bar = document.createElement('div')
      bar.className = 'jira-assignee-bar'
      assignees.forEach(a => {
        const btn = makeAvatarBtn(a.name, a.id, a.avatar, activeAssigneeId === a.id, () => {
          activeAssigneeId = activeAssigneeId === a.id ? '' : a.id
          void renderBoard(issues, container)
        })
        bar.append(btn)
      })
      wrap.append(bar)
    }

    const board = document.createElement('div')
    board.className = 'jira-board'

    for (const lane of lanes) {
      const title = laneTitle(lane)
      const colEl = document.createElement('div')
      colEl.className = 'jira-board-col'

      const colHeader = document.createElement('div')
      colHeader.className = 'jira-board-col-header'
      const colTitle = document.createElement('span')
      colTitle.textContent = title
      const colCount = document.createElement('span')
      colCount.className = 'jira-board-col-count'
      colCount.textContent = String(lane.issues.length)
      colHeader.append(colTitle, colCount)

      const cards = document.createElement('div')
      cards.className = 'jira-board-cards'
      for (const issue of lane.issues) cards.append(makeCard(issue, title))

      colEl.addEventListener('dragover', e => { e.preventDefault(); colEl.classList.add('drag-over') })
      colEl.addEventListener('dragleave', e => { if (!colEl.contains(e.relatedTarget as Node)) colEl.classList.remove('drag-over') })
      colEl.addEventListener('drop', async e => {
        e.preventDefault()
        colEl.classList.remove('drag-over')
        const key = e.dataTransfer?.getData('text/plain')
        const fromCol = e.dataTransfer?.getData('jira-from-col')
        if (!key || fromCol === title) return
        const card = board.querySelector(`[data-issue-key="${key}"]`) as HTMLElement | null
        if (card) card.classList.add('jira-card-moving')
        try {
          await jira.moveToLane(key, { name: lane.name, category: lane.category }, agileColumns)
          // The core decides which lane a status falls in: ask for the board again.
          cachedIssues = selectedBoardId ? await jira.fetchBoardIssues(selectedBoardId) : await searchIssues(lastJql)
          await renderBoard(cachedIssues, container)
        } catch {
          if (card) card.classList.remove('jira-card-moving')
        }
      })

      colEl.append(colHeader, cards)
      board.append(colEl)
    }

    wrap.append(board)
    container.replaceChildren(wrap)
  }

  const { makeCard, makeAvatarBtn } = buildJiraCards({ openIssue: issue => { void showIssueDetail(issue) } })

  const jiraDrawerDeps: JiraIssueDrawerDeps = {
    jira, detailPane,
    getViewMode: () => viewMode, getSelectedBoardId: () => selectedBoardId,
    getAgileColumns: () => agileColumns, setAgileColumns: cols => { agileColumns = cols },
    getCachedIssues: () => cachedIssues, setCachedIssues: issues => { cachedIssues = issues },
    resetAssigneeFilter: () => { activeAssigneeId = '' },
  }
  const showIssueDetail = (it: JiraIssue): Promise<void> => showIssueDetailView(jiraDrawerDeps, it)

  type Field = ReturnType<typeof field>
  // The form as typed; the core checks it, resolves the assignee and creates it.
  const newIssue = (project: Field, type: Field, assignee: Field, summary: string, description: string): NewIssue => ({
    project: project.input.value.trim(),
    kind: type.input.value.trim(),
    summary,
    description,
    assigneeEmail: assignee.input.value.trim(),
  })

  // ---- create ----
  const showCreate = (): void => {
    const project = field(i18nT('jira.projectKeyEGBen'))
    const type = field(i18nT('common.type'), 'Task')
    const summary = field(i18nT('common.summary'))
    const assignee = field(i18nT('jira.assignToEmailOptional'), activeAccount?.email ?? '')
    const descLabel = document.createElement('label')
    descLabel.className = 'jira-field'
    descLabel.textContent = i18nT('jira.description')
    const desc = document.createElement('textarea')
    desc.className = 'jira-textarea'
    descLabel.appendChild(desc)
    const create = document.createElement('button')
    create.className = 'jira-primary'
    create.textContent = i18nT('jira.createIssue')
    const status = note('')
    create.addEventListener('click', async () => {
      const issue = newIssue(project, type, assignee, summary.input.value.trim(), desc.value)
      if (!issue.project || !issue.summary) { status.textContent = i18nT('jira.projectAndSummaryAreRequired'); return }
      status.textContent = i18nT('common.creating')
      try {
        const key = await jira.createIssue(issue)
        status.textContent = i18nT('jira.created', { key: key || 'ok' })
      } catch (e) {
        status.textContent = String(e)
      }
    })
    const bulkLink = document.createElement('a')
    bulkLink.className = 'jira-hint-link'
    bulkLink.textContent = i18nT('jira.importMultiple')
    bulkLink.addEventListener('click', () => showBulk())
    const body = document.createElement('div')
    body.className = 'jira-config'
    body.append(project.row, type.row, summary.row, assignee.row, descLabel, create, bulkLink, status)
    showDetail(detailHeader(i18nT('jira.newIssue'), mkBtn('arrow-left', i18nT('common.back'), () => showIssues())), body)
  }

  // ---- bulk import ----
  const showBulk = (): void => {
    const project = field(i18nT('jira.projectKeyEGKan'))
    const type = field(i18nT('common.type'), 'Task')
    const assignee = field(i18nT('jira.assignToEmailOptional'), activeAccount?.email ?? '')
    const taLabel = document.createElement('label')
    taLabel.className = 'jira-field'
    taLabel.textContent = i18nT('jira.oneIssuePerLineFormatSummaryDescription')
    const ta = document.createElement('textarea')
    ta.className = 'jira-textarea'
    ta.placeholder = i18nT('common.dockerPanelManageContainersSqlRunnerRunCustom')
    taLabel.appendChild(ta)
    const status = note('')
    const create = document.createElement('button')
    create.className = 'jira-primary'
    create.textContent = i18nT('jira.createAll')
    create.addEventListener('click', async () => {
      const template = newIssue(project, type, assignee, '', '')
      const hasLines = ta.value.trim() !== ''
      if (!template.project || !hasLines) { status.textContent = i18nT('jira.projectAndAtLeastOneLineAreRequired'); return }
      status.textContent = i18nT('common.creating')
      try {
        const report = await jira.createBulk(template, ta.value)
        const errors = report.errors.length ? i18nT('jira.errors', { errors: report.errors.join(' · ') }) : ''
        status.textContent = i18nT('jira.createdSummary', { created: report.created.length, total: report.total, errors })
      } catch (e) {
        status.textContent = String(e)
      }
    })
    const body = document.createElement('div')
    body.className = 'jira-config'
    body.append(project.row, type.row, assignee.row, taLabel, create, status)
    showDetail(detailHeader(i18nT('jira.importIssues'), mkBtn('arrow-left', i18nT('common.back'), () => showCreate())), body)
  }

  // ---- boot ----
  // On the account every client opens on (the core's rule), showing its board.
  loadAccounts().then(async () => {
    const ids: string[] = []
    for (const account of accounts) ids.push(account.id)
    const id = await openingAccount(ids).catch(() => null)
    const opening = accounts.find(a => a.id === id)
    if (opening) void openAccount(opening)
  })

  return { element: root }
}

