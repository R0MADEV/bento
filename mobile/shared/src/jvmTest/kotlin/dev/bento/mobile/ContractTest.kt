package dev.bento.mobile

import dev.bento.mobile.data.Opened
import dev.bento.mobile.domain.CodeToken
import dev.bento.mobile.domain.DiffLine
import dev.bento.mobile.domain.FromDaemon
import dev.bento.mobile.domain.JiraAccount
import dev.bento.mobile.domain.JiraBoard
import dev.bento.mobile.domain.JiraBoardView
import dev.bento.mobile.domain.JiraPerson
import dev.bento.mobile.domain.JiraIssueView
import dev.bento.mobile.domain.JiraTransition
import dev.bento.mobile.domain.AgentSession
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.domain.ReviewAction
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewDestination
import dev.bento.mobile.domain.ReviewGroup
import dev.bento.mobile.domain.ReviewOverview
import dev.bento.mobile.domain.ReviewRun
import dev.bento.mobile.domain.ReviewStage
import dev.bento.mobile.domain.ReviewStarted
import dev.bento.mobile.domain.ReviewSummary
import dev.bento.mobile.domain.TaskAgent
import dev.bento.mobile.domain.TaskBadge
import dev.bento.mobile.domain.TaskChange
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.domain.TerminalSize
import dev.bento.mobile.domain.ToDaemon
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The same examples the daemon's tests check (`mobile/contract`), read strictly: a field
 *  the daemon adds or renames fails here until the app knows it. */
class ContractTest {
    private val strict = Json

    private fun contract(name: String): String = File(System.getProperty("bento.contract"), name).readText()

    @Test
    fun theTerminalListDecodes() {
        val terminals = strict.decodeFromString<List<Terminal>>(contract("terminals.json"))

        assertEquals(listOf("pty-1", "pty-mobile-2"), terminals.map(Terminal::id))
        assertEquals("bento-task · feat/login", terminals[1].place)
        assertEquals("claude", terminals[1].agent)
        assertEquals("waiting", terminals[1].activity)
        assertEquals("bell", terminals[1].attention)
        assertEquals(null, terminals[0].attention)
        assertEquals("calling", terminals[1].tone)
        assertEquals("quiet", terminals[0].tone)
    }

    @Test
    fun theTaskListDecodes() {
        val projects = strict.decodeFromString<List<TaskProject>>(contract("tasks.json"))

        val tasks = projects.single().tasks
        assertEquals(listOf("main", "feat/login"), tasks.map { it.branch })
        assertEquals(TaskBadge(kind = "aheadBehind", ahead = 2, behind = 1), tasks[1].badges.first())
        assertEquals(TaskBadge(kind = "changes", count = 3), tasks[1].badges.last())
        assertEquals(TaskBadge(kind = "pr", state = "OPEN", failed = 1, pending = 0, attention = true, headline = "failed"), tasks[1].badges[1])
        assertEquals(TaskBadge(kind = "rebase", current = 2, total = 5), tasks[1].badges[2])
        assertEquals(TaskBadge(kind = "backup"), tasks[1].badges[4])
        assertEquals(TaskAgent(id = "pty-mobile-2", agent = "claude", activity = "waiting", attention = "bell", tone = "calling"), tasks[1].agents.single())
        assertEquals(emptyList(), tasks[0].agents)
    }

    @Test
    fun anAgentsSessionsDecode() {
        val sessions = strict.decodeFromString<List<AgentSession>>(contract("agent-sessions.json"))

        assertEquals(AgentSession(agent = "claude", id = "d20b7ada-88c8-4ee7-b4f1-78de4afbfe8c", updatedAt = 1_796_900_000_000), sessions.first())
        assertEquals(listOf("claude", "codex"), sessions.map { it.agent })
    }

    @Test
    fun aTasksChangesDecode() {
        val change = strict.decodeFromString<List<TaskChange>>(contract("task-changes.json")).single()

        assertEquals(TaskChange(path = "src/login.ts", state = "unstaged", added = 1, removed = 1), change)
    }

    @Test
    fun aFilesLinesDecode() {
        val lines = strict.decodeFromString<List<DiffLine>>(contract("task-file.json"))

        assertEquals(listOf("hunk", "removed", "added"), lines.map { it.kind })
        assertEquals(2, lines.last().newNo)
        assertEquals(null, lines.last().oldNo)
        assertEquals(listOf(CodeToken("keyword", "const"), CodeToken("plain", " retries = "), CodeToken("number", "3")), lines.last().tokens)
        assertEquals(emptyList(), lines.first().tokens)
    }

    @Test
    fun theJiraAccountsDecodeWithoutEmailOrToken() {
        val accounts = strict.decodeFromString<List<JiraAccount>>(contract("jira-accounts.json"))

        assertEquals(JiraAccount(id = "acme.atlassian.net", site = "https://acme.atlassian.net", board = JiraBoard(12, "COMMS DEV open sprints"), opening = true), accounts.first())
        assertEquals(null, accounts.last().board)
    }

    @Test
    fun aJiraBoardDecodes() {
        val board = strict.decodeFromString<JiraBoardView>(contract("jira-board.json"))
        val lanes = board.lanes
        assertEquals(listOf(JiraPerson(id = "a-1", name = "Ana", avatar = "")), board.people)
        assertEquals("a-1", board.me)

        assertEquals("DEITU-12", lanes.first().issues.single().key)
        assertEquals("Story", lanes.first().issues.single().kind)
        assertEquals(null, lanes.first().category)
        assertEquals("done", lanes.last().category)
    }

    @Test
    fun aJiraIssueDecodes() {
        val issue = strict.decodeFromString<JiraIssueView>(contract("jira-issue.json"))

        assertEquals("**Retener:** re-INVITE en `Sip.ts:488`", issue.description)
        assertEquals("es *muy* claro", issue.comments.single().body)
        assertEquals(JiraTransition(id = "31", name = "Done", toId = "10002", toName = "Done", toCategory = "done"), issue.transitions.single())
    }

    @Test
    fun anOpenedTerminalDecodes() {
        assertEquals(Opened("pty-mobile-1a2b3c4d"), strict.decodeFromString<Opened>(contract("opened.json")))
    }

    @Test
    fun theSocketMessagesAreReadAndWrittenAsTheDaemonDoes() {
        val socket = strict.parseToJsonElement(contract("socket.json")).jsonObject
        val fromDaemon = socket.getValue("fromDaemon").jsonArray.map { FromDaemon.read(it.toString()) }

        assertEquals(
            listOf(FromDaemon.Size(TerminalSize(rows = 40, cols = 120)), FromDaemon.Title("vim notes.md"), FromDaemon.Exit),
            fromDaemon,
        )
        val resize = socket.getValue("toDaemon").jsonArray.single()
        assertEquals(resize, strict.parseToJsonElement(ToDaemon.resize(TerminalSize(rows = 30, cols = 90))))
    }

    @Test
    fun thePairingLinkGivesTheDaemonAndItsToken() {
        val example = strict.parseToJsonElement(contract("pairing.json")).jsonObject
        fun field(name: String) = example.getValue(name).jsonPrimitive.content

        val expected = Pairing(baseUrl = "http://${field("host")}:${field("port")}", token = field("token"))
        assertEquals(expected, Pairing.parse(field("url")))
    }

    @Test
    fun theReviewsOfAProjectDecode() {
        val runs = strict.decodeFromString<List<ReviewRun>>(contract("review-runs.json"))

        assertEquals(ReviewStage(index = 2, total = 3, agent = "codex"), runs[0].stage)
        assertEquals(null, runs[1].branch)
        assertEquals("sin cuota", runs[1].error)
        assertEquals(1_798_420_090_000, runs[1].endedAt)
        assertEquals(true, runs[0].inTerminal)
        assertEquals("/Users/me/bento-login", runs[0].task)
        assertEquals(listOf("pty-review-1798420459448-0", "pty-review-1798420459448-1"), runs[0].terminals)
    }

    /** Every project's reviews, as Tasks lists the tasks: a project without any still listed. */
    @Test
    fun theReviewsByProjectDecode() {
        val groups = strict.decodeFromString<List<ReviewGroup>>(contract("review-groups.json"))

        assertEquals(listOf("bento", "deitu"), groups.map { it.name })
        assertEquals(listOf("1798420459448", "1798420000000"), groups[0].rows.map { it.id })
        assertEquals("working", groups[0].rows[0].activity)
        assertEquals(null, groups[0].rows[1].activity)
        assertEquals(emptyList(), groups[1].rows)
    }

    /** What each row allows and opens is the daemon's: the app reads it, never works it out. */
    @Test
    fun eachRowSaysWhatItAllowsAndWhatItOpens() {
        val rows = strict.decodeFromString<List<ReviewGroup>>(contract("review-groups.json"))[0].rows

        assertEquals(true, rows[0].live)
        assertEquals(listOf(ReviewAction.Stop), rows[0].rowActions)
        assertEquals(ReviewDestination.Terminal("pty-review-1798420459448-0"), rows[0].destination)
        assertEquals("bento-login", rows[0].folder)
        assertEquals(listOf("claude", "codex"), rows[0].agentList)
        assertEquals(false, rows[1].live)
        assertEquals(listOf(ReviewAction.Relaunch, ReviewAction.Dismiss), rows[1].rowActions)
        assertEquals(ReviewDestination.Report("1798420000000"), rows[1].destination)
        assertEquals(null, rows[1].folder)
    }

    /** The whole list and its sums, as every client paints them. */
    @Test
    fun theReviewOverviewDecodes() {
        val overview = strict.decodeFromString<ReviewOverview>(contract("review-overview.json"))

        assertEquals(listOf("bento", "deitu"), overview.groups.map { it.name })
        assertEquals(ReviewSummary(done = 1, total = 2, live = 1), overview.summary)
        assertEquals(listOf(ReviewAction.Dismiss), overview.groups[0].rows[1].rowActions)
    }

    /** The agents a review can be launched with, in the order the daemon offers them. */
    @Test
    fun theReviewAgentsDecode() {
        val agents = strict.decodeFromString<List<ReviewAgent>>(contract("review-agents.json"))

        assertEquals(ReviewAgent(id = "claude", label = "Claude"), agents.first())
        assertEquals(listOf("claude", "codex", "opencode"), agents.map { it.id })
    }

    @Test
    fun aStartedReviewDecodes() {
        val started = ReviewStarted(runId = "1798420459448", fresh = true, task = "/Users/me/bento-login", terminals = listOf("pty-review-1798420459448-0"), error = null)
        assertEquals(started, strict.decodeFromString<ReviewStarted>(contract("review-started.json")))
    }
}
