import { icon } from '../../ui/helpers/icons'
import { iconBtn } from '../tasks/tasksPanelHelpers'
import { reviewT } from './i18n'
import { projectName } from './reviewProject'

// The Review sidebar laid out as the Tasks one: its settings behind the gear
// of the header, and at the foot the project (its folder, then the list of
// projects), what to review with the ★ that launches it, and the bars that
// sum the reviews up. Tasks' own classes, so both sidebars read the same.

export interface ReviewSettings {
  button: HTMLButtonElement
  panel: HTMLElement
}

/** The review's settings (base, agents, comparing them…), shown by the gear. */
export function buildReviewSettings(contents: HTMLElement[]): ReviewSettings {
  const panel = Object.assign(document.createElement('div'), { className: 'review-settings hidden' })
  panel.append(...contents)
  const button = iconBtn('settings', reviewT('reviewSettings'), () => { panel.classList.toggle('hidden') })
  button.classList.add('review-settings-btn')
  return { button, panel }
}

export interface ReviewFootDeps {
  getRepoPath: () => string
  /** Opens another folder, as the folder of Tasks adds a project. */
  pickRepo: () => void
  projectSelect: HTMLSelectElement
}

export interface ReviewFoot {
  /** The rows, top to bottom, for the sidebar's footer. */
  rows: HTMLElement[]
  targetInput: HTMLInputElement
  suggestions: HTMLElement
  /** The ★ that launches the review of what was picked. */
  launchBtn: HTMLButtonElement
  /** Where the bars go. */
  progress: HTMLElement
  /** The folder's name follows the project open. */
  updateRepo: () => void
}

function folderName(repo: string): string {
  if (!repo) return reviewT('openRepo')
  return projectName(repo)
}

export function buildReviewFoot(deps: ReviewFootDeps): ReviewFoot {
  const repoBtn = Object.assign(document.createElement('button'), { type: 'button', className: 'tasks-repo-btn', title: reviewT('openRepo') })
  const updateRepo = (): void => {
    const iconSlot = Object.assign(document.createElement('span'), { innerHTML: icon('folder') })
    repoBtn.replaceChildren(iconSlot, Object.assign(document.createElement('span'), { textContent: folderName(deps.getRepoPath()) }))
  }
  updateRepo()
  repoBtn.addEventListener('click', deps.pickRepo)
  const repoRow = Object.assign(document.createElement('div'), { className: 'tasks-repo-row' })
  repoRow.append(repoBtn)

  const targetInput = Object.assign(document.createElement('input'), { className: 'tasks-name-input review-target-input', type: 'text', placeholder: reviewT('reviewTarget') })
  const suggestions = Object.assign(document.createElement('div'), { className: 'review-target-suggestions hidden' })
  const targetWrap = Object.assign(document.createElement('div'), { className: 'review-target-wrap' })
  targetWrap.append(targetInput, suggestions)
  const launchBtn = iconBtn('star', reviewT('launchReview'), () => {})
  launchBtn.classList.add('review-launch-btn')
  const create = Object.assign(document.createElement('div'), { className: 'tasks-create review-create' })
  create.append(deps.projectSelect, targetWrap, launchBtn)

  const progress = Object.assign(document.createElement('div'), { className: 'tasks-progress' })
  return { rows: [repoRow, create, progress], targetInput, suggestions, launchBtn, progress, updateRepo }
}
