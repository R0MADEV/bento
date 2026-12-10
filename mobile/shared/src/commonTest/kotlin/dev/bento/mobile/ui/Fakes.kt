package dev.bento.mobile.ui

import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.Agents
import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.DiffLine
import dev.bento.mobile.domain.Jira
import dev.bento.mobile.domain.JiraAccount
import dev.bento.mobile.domain.JiraBoard
import dev.bento.mobile.domain.JiraIssueView
import dev.bento.mobile.domain.JiraBoardView
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.domain.PairingStore
import dev.bento.mobile.domain.TaskChange
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.domain.Tasks
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.domain.TerminalConnector
import dev.bento.mobile.domain.TerminalLink
import dev.bento.mobile.domain.Terminals
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow

class FakeLink : TerminalLink {
    private val arriving = Channel<String>(Channel.UNLIMITED)
    val sent = mutableListOf<String>()
    var isClosed = false

    override val incoming: Flow<String> = arriving.receiveAsFlow()

    fun arrive(text: String) {
        arriving.trySend(text)
    }

    /** The daemon closes the socket. */
    fun end() {
        arriving.close()
    }

    override suspend fun send(text: String) {
        sent += text
    }

    override suspend fun close() {
        isClosed = true
    }
}

/** Answers each connection with the next link, or fails when there is none left. */
class FakeConnector(vararg links: FakeLink?) : TerminalConnector {
    private val pending = ArrayDeque(links.toList())
    var attempts = 0

    override suspend fun connect(id: String): TerminalLink {
        attempts++
        return pending.removeFirstOrNull() ?: throw IllegalStateException("refused")
    }
}

class FakeTerminals(var listed: List<Terminal> = emptyList()) : Terminals {
    var failure: Exception? = null
    val closed = mutableListOf<String>()

    /** The task each list and open was for. */
    val asked = mutableListOf<String?>()

    override suspend fun list(task: String?): List<Terminal> {
        asked += task
        failure?.let { throw it }
        return listed
    }

    override suspend fun open(task: String?): String {
        asked += task
        failure?.let { throw it }
        return "pty-new"
    }

    override suspend fun close(id: String) {
        closed += id
    }
}

class FakeTasks(var listed: List<TaskProject> = emptyList(), var changed: List<TaskChange> = emptyList()) : Tasks {
    var failure: Exception? = null

    /** The task each changes request was for. */
    val askedChanges = mutableListOf<String>()

    override suspend fun projects(): List<TaskProject> {
        failure?.let { throw it }
        return listed
    }

    override suspend fun changes(task: String): List<TaskChange> {
        askedChanges += task
        failure?.let { throw it }
        return changed
    }

    /** Each file's lines, by path; a path missing here fails. */
    val diffs = mutableMapOf<String, List<DiffLine>>()

    /** The files whose lines were asked for. */
    val askedFiles = mutableListOf<String>()

    override suspend fun fileDiff(task: String, path: String): List<DiffLine> {
        askedFiles += path
        return diffs[path] ?: throw DaemonError.Failed(404)
    }
}

class FakeJira(
    var accounts: List<JiraAccount> = emptyList(),
    var view: JiraBoardView = JiraBoardView(lanes = emptyList()),
    var issue: JiraIssueView? = null,
) : Jira {
    var failure: Exception? = null

    /** Each board asked for: account, board, whose. */
    val askedBoards = mutableListOf<Triple<String, Long?, String?>>()

    /** Each choice kept: account and board (null: its open issues). */
    val choices = mutableListOf<Pair<String, JiraBoard?>>()
    val askedIssues = mutableListOf<String>()
    val moves = mutableListOf<String>()
    val comments = mutableListOf<String>()

    /** As the daemon: one account is always the one to open on, the first when none was chosen. */
    override suspend fun accounts(): List<JiraAccount> {
        failure?.let { throw it }
        val oneIsMarked = accounts.any { it.opening }
        if (oneIsMarked || accounts.isEmpty()) return accounts
        return listOf(accounts.first().copy(opening = true)) + accounts.drop(1)
    }

    /** Each board search: its text. */
    val boardSearches = mutableListOf<String>()

    override suspend fun boards(account: String, filter: String): List<JiraBoard> {
        boardSearches += filter
        return listOf(JiraBoard(id = 7, name = "Deitu"))
    }

    override suspend fun board(account: String, board: Long?, assignee: String?): JiraBoardView {
        askedBoards += Triple(account, board, assignee)
        failure?.let { throw it }
        return view
    }

    /** As the daemon: the choice is what the accounts say from then on. */
    override suspend fun choose(account: String, board: JiraBoard?) {
        choices += account to board
        accounts = accounts.map { it.copy(board = if (it.id == account) board else it.board, opening = it.id == account) }
    }

    override suspend fun issue(account: String, key: String): JiraIssueView {
        askedIssues += key
        failure?.let { throw it }
        return issue ?: throw DaemonError.Failed(404)
    }

    override suspend fun move(account: String, key: String, transition: String) {
        failure?.let { throw it }
        moves += transition
    }

    override suspend fun comment(account: String, key: String, text: String) {
        failure?.let { throw it }
        comments += text
    }
}

class FakeStore(var kept: Pairing? = null) : PairingStore {
    override fun load(): Pairing? = kept

    override fun save(pairing: Pairing) {
        kept = pairing
    }

    override fun clear() {
        kept = null
    }
}

fun terminal(id: String, title: String = "zsh") = Terminal(id = id, title = title, cwd = "/u/bento")

class FakeAgents(var listed: List<AgentSession> = emptyList()) : Agents {
    var failure: Exception? = null

    /** Each resume asked for: agent and session. */
    val resumed = mutableListOf<Pair<String, String>>()

    override suspend fun sessions(task: String): List<AgentSession> {
        failure?.let { throw it }
        return listed
    }

    override suspend fun resume(task: String, agent: String, session: String): String {
        failure?.let { throw it }
        resumed += agent to session
        return "pty-mobile-$session"
    }
}
