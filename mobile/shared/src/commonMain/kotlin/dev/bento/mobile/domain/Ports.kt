package dev.bento.mobile.domain

import kotlinx.coroutines.flow.Flow

/** The terminals on the Mac: what the screens ask the daemon for. */
interface Terminals {
    /** The general ones, or with [task] (its folder) the ones docked to that task. */
    suspend fun list(task: String? = null): List<Terminal>

    /** Opens a new one, in the Mac's home folder or docked to [task], and answers with its id. */
    suspend fun open(task: String? = null): String

    suspend fun close(id: String)
}

/** The tasks of the projects shared with the desktop app. */
interface Tasks {
    suspend fun projects(): List<TaskProject>

    /** What the task at [task] (its folder) has not committed. */
    suspend fun changes(task: String): List<TaskChange>

    /** The diff of one of those files, [path], as numbered lines. */
    suspend fun fileDiff(task: String, path: String): List<DiffLine>
}

/** A task's agents: the sessions they left in its folder, and resuming one. */
interface Agents {
    suspend fun sessions(task: String): List<AgentSession>

    /** Resumes [session] of [agent] in a terminal docked to [task]; its id. */
    suspend fun resume(task: String, agent: String, session: String): String
}

/** Jira, through the accounts saved on the Mac. */
interface Jira {
    suspend fun accounts(): List<JiraAccount>

    /** The account's boards whose name has [filter]: Jira gives only the first ones of all. */
    suspend fun boards(account: String, filter: String = ""): List<JiraBoard>

    /** A board's lanes, or with no [board] the account's open issues; [assignee] keeps a board's
     *  issues of one person. */
    suspend fun board(account: String, board: Long?, assignee: String?): JiraBoardView

    /** The account is now the one in use, showing [board] (none: its open issues), for every
     *  client: the desktop, the CLI and the phone open on it. */
    suspend fun choose(account: String, board: JiraBoard?)

    suspend fun issue(account: String, key: String): JiraIssueView

    /** Moves the issue by the transition with id [transition]. */
    suspend fun move(account: String, key: String, transition: String)

    suspend fun comment(account: String, key: String, text: String)
}

/** The daemon's AI reviews: it runs them on everyone's behalf, so leaving one only stops
 *  following it. */
interface Reviews {
    /** Every project's reviews, by project, as Tasks lists the tasks, and their sums. */
    suspend fun overview(): ReviewOverview

    /** The agents a review can be launched with, in the order the daemon offers them. */
    suspend fun agents(): List<ReviewAgent>

    suspend fun branches(cwd: String): List<String>

    /** Launches one of [branch] (none: the uncommitted changes) with [agents], or answers
     *  with the same review already running. */
    suspend fun start(cwd: String, branch: String?, agents: String): ReviewStarted

    /** What review [id] said so far, then the rest as it comes, until it ends. */
    fun follow(id: String): Flow<ReviewFrame>

    suspend fun cancel(id: String)

    suspend fun relaunch(id: String): ReviewStarted

    /** Takes a finished one off the list. */
    suspend fun dismiss(id: String)
}

/** Opens a terminal's socket. */
fun interface TerminalConnector {
    suspend fun connect(id: String): TerminalLink
}

/** An open socket to one terminal. */
interface TerminalLink {
    /** What the daemon sends, as text; it ends when the socket closes. */
    val incoming: Flow<String>

    suspend fun send(text: String)

    suspend fun close()
}

/** Where the pairing is kept between launches. The token opens a shell on the Mac, so
 *  each platform keeps it in its secure store (Keychain, Keystore). */
interface PairingStore {
    fun load(): Pairing?

    fun save(pairing: Pairing)

    fun clear()
}

/** What the app remembers between launches that is no secret: kept in the platform's
 *  plain settings (SharedPreferences, UserDefaults). */
interface Preferences {
    /** The terminal's letter size the last pinch left, or null before the first one. */
    fun fontSize(): Int?

    fun keepFontSize(fontSize: Int)

    /** The text scale (1 = as drawn) the A− / A+ of [section] left, or null before the first. */
    fun textScale(section: String): Float?

    fun keepTextScale(section: String, scale: Float)
}

/** Why the daemon could not answer. */
sealed class DaemonError(message: String, cause: Throwable? = null) : Exception(message, cause) {
    class Unauthorized : DaemonError("the token is not valid")

    class Unreachable(cause: Throwable) : DaemonError("the daemon cannot be reached", cause)

    class Failed(val status: Int) : DaemonError("the daemon answered $status")
}
