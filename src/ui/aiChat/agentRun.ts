import { invoke } from '@tauri-apps/api/core'
import { t as i18nT } from '../../i18n'
import { agentLabel, toAgentType, type AgentType, type ChatMessage } from '../../core/ai/config'
import { expandInput } from '../../core/ai/prompts'
import { startAgent } from '../../adapters/agentRunner'
import type { ChatConversationContext } from '../../core/ai/chatHistory'
import { askReview } from '../../panels/review/reviewAsk'
import { createStreamPainter } from './streamPainter'

// Send a message to a CLI agent. A conversation about a review asks the
// daemon (`review.ask`), as the phone and the CLI do, so the session, the
// branch it reads and the answer filed under the review are decided once for
// every client. Any other conversation runs the agent here, retrying with
// another when the first is overloaded.

// The session the agent can continue in `cwd`, by the rule shared with the
// daemon (`bento_sessions::resumable_in_place`); null means starting afresh.
const verifyResumableSession = (agent: AgentType, cwd: string, sessionId: string): Promise<string | null> =>
  invoke<string | null>('agent_resumable_session', { agent, cwd, sessionId }).catch(() => null)

// The agents to ask, in order, after `agent` failed with `error`: the others
// when it ran out of capacity, none otherwise (`bento_review::failover`, the
// rule the daemon follows for review questions too). The transcript carries
// the context from one to the next.
const failoverAgents = (agent: AgentType, error: string): Promise<AgentType[]> =>
  invoke<AgentType[]>('agent_failover', { agent, error })
    .then(agents => Array.isArray(agents) ? agents : [])
    .catch(() => [])

export interface AgentRunDeps {
  input: HTMLTextAreaElement
  agentSelect: HTMLSelectElement
  session: { id: string | null; context: string }
  context: () => ChatConversationContext | undefined
  activeProjectPath: () => string
  messages: () => ChatMessage[]
  setPending: (message: ChatMessage | null) => void
  openSettings: () => void
  renderThread: () => void
  persistHistory: () => void
  beginBusy: () => void
  endBusy: () => void
  customExecutable: () => string
  customArgs: () => string
}

export function buildAgentRun(deps: AgentRunDeps): (text: string) => Promise<void> {
  // Shows `text` as the answer in progress and keeps it: repainted once a
  // frame and saved once the chunks pause (`createStreamPainter`).
  const show = createStreamPainter(deps.renderThread, deps.persistHistory)

  async function askAboutReview(review: ChatConversationContext, agent: AgentType, question: string, assistant: ChatMessage): Promise<void> {
    let answer = ''
    const error = await askReview({
      id: crypto.randomUUID(),
      cwd: review.projectPath,
      branch: review.branch ?? null,
      runId: review.runId ?? null,
      agent,
      question,
    }, chunk => {
      deps.setPending(null)
      answer += chunk
      show(assistant, answer)
    })
    if (error) show(assistant, answer ? `${answer}\n\n⚠️ ${error}` : `⚠️ ${error}`)
    else if (!answer) show(assistant, i18nT('common.emptyModelResponse'))
  }

  async function runHere(agent: AgentType, projectPath: string, text: string, assistant: ChatMessage): Promise<void> {
    const sessionContext = `${agent}\0${projectPath}`
    const rawSessionId = deps.session.context === sessionContext ? deps.session.id : null
    // Run fresh if the session can't be resumed (else the agent exits with a bare error).
    const resumeSessionId = rawSessionId ? await verifyResumableSession(agent, projectPath, rawSessionId) : null
    let awaitingFirstChunk = true
    const runAttempt = async (attemptAgent: AgentType, resumeId: string | null): Promise<string | null> => {
      awaitingFirstChunk = true
      const attemptLabel = agentLabel(attemptAgent)
      let attemptError: string | null = null
      const handle = startAgent({
        agent: attemptAgent,
        message: expandInput(text),
        history: deps.messages().slice(0, -1),
        projectPath,
        sessionId: resumeId,
        customExecutable: deps.customExecutable().trim() || undefined,
        customArgs: deps.customArgs().trim() ? deps.customArgs().trim().split(/\s+/) : undefined,
      }, chunk => {
        if (awaitingFirstChunk) { assistant.content = ''; awaitingFirstChunk = false; deps.setPending(null) }
        show(assistant, assistant.content + chunk)
      }, sessionId => {
        deps.session.id = sessionId
        deps.session.context = sessionContext
        if (awaitingFirstChunk) assistant.content = i18nT('common.emptyModelResponse')
        deps.setPending(null)
        deps.renderThread()
      }, error => {
        attemptError = error
      }, tool => {
        if (awaitingFirstChunk) { assistant.content = `${attemptLabel}: ${tool.slice(0, 1_000)}`; deps.renderThread() }
      })
      try { await handle.ready; await handle.completed }
      catch (error) { attemptError = error instanceof Error ? error.message : String(error) }
      finally { handle.unlisten() }
      return attemptError
    }

    // 1) resume the last session; 2) if that fails, same agent fresh; 3) if it
    // hit a token/rate limit, continue with another agent — the transcript
    // travels as context, so no session transfer is needed.
    let runError = await runAttempt(agent, resumeSessionId)
    if (runError && resumeSessionId) runError = await runAttempt(agent, null)
    const fallbacks = runError ? await failoverAgents(agent, runError) : []
    for (const fallback of fallbacks) {
      assistant.content = i18nT('common.agentWorking', { agent: agentLabel(fallback) })
      deps.renderThread()
      runError = await runAttempt(fallback, null)
      if (!runError) break
    }
    if (runError) show(assistant, `⚠️ ${runError}`)
  }

  async function sendToAgent(text: string): Promise<void> {
    const conversationContext = deps.context()
    const projectPath = conversationContext?.projectPath ?? deps.activeProjectPath()
    if (!projectPath) {
      deps.openSettings()
      return
    }
    deps.input.value = ''
    deps.input.style.height = 'auto'
    const question = expandInput(text)
    deps.messages().push({ role: 'user', content: question })
    const agent = toAgentType(deps.agentSelect.value)
    const assistant: ChatMessage = { role: 'assistant', content: i18nT('common.agentWorking', { agent: agentLabel(agent) }) }
    deps.setPending(assistant)
    deps.messages().push(assistant)
    deps.renderThread()
    deps.persistHistory()
    deps.beginBusy()
    try {
      if (conversationContext?.branch) await askAboutReview(conversationContext, agent, question, assistant)
      else await runHere(agent, projectPath, text, assistant)
    } finally {
      deps.setPending(null)
      deps.renderThread()
      deps.persistHistory()
      deps.endBusy()
    }
  }

  return sendToAgent
}
