package dev.bento.mobile.data

import dev.bento.mobile.domain.DaemonError
import dev.bento.mobile.domain.JiraBoard
import dev.bento.mobile.domain.Pairing
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewFrame
import dev.bento.mobile.domain.ReviewSummary
import io.ktor.client.engine.mock.MockEngine
import io.ktor.client.engine.mock.MockRequestHandleScope
import io.ktor.client.engine.mock.respond
import io.ktor.client.request.HttpRequestData
import io.ktor.client.request.HttpResponseData
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.http.headersOf
import kotlin.test.Test
import kotlinx.io.IOException
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.runTest

class DaemonClientTest {
    private val pairing = Pairing(baseUrl = "http://100.64.0.7:7878", token = "s3cret")
    private val requests = mutableListOf<HttpRequestData>()

    private fun client(answer: suspend MockRequestHandleScope.(HttpRequestData) -> HttpResponseData) =
        DaemonClient(pairing, MockEngine { request -> requests += request; answer(request) })

    private fun MockRequestHandleScope.json(body: String, status: HttpStatusCode = HttpStatusCode.OK) =
        respond(body, status, headersOf("Content-Type", "application/json"))

    @Test
    fun theTerminalsAreAskedForWithTheToken() = runTest {
        val terminals = client {
            json("""[{"id":"pty-1","title":"zsh","cwd":"/u/bento","branch":null,"agent":null,"scope":null,"later":1}]""")
        }.list()

        assertEquals(listOf("pty-1"), terminals.map { it.id })
        assertEquals(HttpMethod.Get, requests.single().method)
        assertEquals("http://100.64.0.7:7878/api/terminals?token=s3cret", requests.single().url.toString())
    }

    /** Pairing asks the daemon once whether the link works, and lets the client go after. */
    @Test
    fun aPairingIsCheckedByAskingTheDaemonForItsTerminals() = runTest {
        reaches(pairing, MockEngine { request -> requests += request; json("[]") })

        assertEquals("/api/terminals", requests.single().url.encodedPath)
    }

    @Test
    fun aPairingTheDaemonRefusesDoesNotReachIt() = runTest {
        assertFailsWith<DaemonError.Unauthorized> {
            reaches(pairing, MockEngine { respond("", HttpStatusCode.Unauthorized) })
        }
    }

    @Test
    fun openingOneAnswersWithItsId() = runTest {
        val id = client { json("""{"id":"pty-mobile-9"}""") }.open()

        assertEquals("pty-mobile-9", id)
        assertEquals(HttpMethod.Post, requests.single().method)
        assertEquals("/api/terminals", requests.single().url.encodedPath)
    }

    @Test
    fun aTasksTerminalsAreListedAndOpenedByItsFolder() = runTest {
        val daemon = client { request ->
            if (request.method == HttpMethod.Post) json("""{"id":"pty-mobile-3"}""") else json("[]")
        }

        daemon.list(task = "/u/bento-login")
        daemon.open(task = "/u/bento-login")
        daemon.list()

        assertEquals(listOf("/u/bento-login", "/u/bento-login", null), requests.map { it.url.parameters["task"] })
    }

    @Test
    fun theTasksComeGroupedByProject() = runTest {
        val projects = client {
            json("""[{"repo":"/u/bento","name":"bento","tasks":[{"path":"/u/bento","branch":"main","isMain":true,"running":false,"badges":[{"kind":"clean"}]}]}]""")
        }.projects()

        assertEquals("bento", projects.single().name)
        assertEquals("main", projects.single().tasks.single().branch)
        assertEquals("http://100.64.0.7:7878/api/tasks?token=s3cret", requests.single().url.toString())
    }

    @Test
    fun aReadThatLosesItsConnectionIsAskedOnceMore() = runTest {
        // A kept-alive connection can die while the app sits idle; the next read must not fail for it.
        var calls = 0
        val terminals = client {
            calls++
            if (calls == 1) throw IOException("unexpected end of stream")
            json("[]")
        }.list()

        assertEquals(emptyList(), terminals)
        assertEquals(2, requests.size)
    }

    @Test
    fun openingATerminalIsNotRepeatedWhenItsConnectionIsLost() = runTest {
        // The daemon may have opened it already: asking again could open a second one.
        assertFailsWith<DaemonError.Unreachable> { client { throw IOException("unexpected end of stream") }.open() }

        assertEquals(1, requests.size)
    }

    @Test
    fun aTasksChangesAreAskedForByItsFolder() = runTest {
        val changes = client {
            json("""[{"path":"a.ts","state":"unstaged","added":1,"removed":0}]""")
        }.changes(task = "/u/bento-login")

        assertEquals("a.ts", changes.single().path)
        assertEquals("/api/tasks/changes", requests.single().url.encodedPath)
        assertEquals("/u/bento-login", requests.single().url.parameters["task"])
    }

    @Test
    fun aFilesLinesAreAskedForByTheTaskAndThePath() = runTest {
        val lines = client { json("""[{"kind":"added","oldNo":null,"newNo":1,"text":"x","tokens":[]}]""") }
            .fileDiff(task = "/u/bento-login", path = "src/a b.ts")

        assertEquals("x", lines.single().text)
        assertEquals("/api/tasks/changes/file", requests.single().url.encodedPath)
        assertEquals("src/a b.ts", requests.single().url.parameters["path"])
        assertEquals("/u/bento-login", requests.single().url.parameters["task"])
    }

    @Test
    fun aJiraBoardIsAskedForByAccountBoardAndWhose() = runTest {
        val daemon = client { json("""{"lanes":[],"people":[],"me":null}""") }

        daemon.board(account = "acme", board = null, assignee = null)
        daemon.board(account = "acme", board = 7, assignee = "a-1")

        assertEquals(listOf(null, "7"), requests.map { it.url.parameters["board"] })
        assertEquals(listOf(null, "a-1"), requests.map { it.url.parameters["assignee"] })
        assertEquals("/api/jira/board", requests.first().url.encodedPath)
        assertEquals("acme", requests.first().url.parameters["account"])
    }

    @Test
    fun movingAnIssueAndCommentingOnItArePosts() = runTest {
        val daemon = client { respond("", HttpStatusCode.NoContent) }

        daemon.move(account = "acme", key = "DEITU-12", transition = "31")
        daemon.comment(account = "acme", key = "DEITU-12", text = "listo")

        assertEquals(listOf(HttpMethod.Post, HttpMethod.Post), requests.map { it.method })
        assertEquals(listOf("/api/jira/transition", "/api/jira/comment"), requests.map { it.url.encodedPath })
        assertEquals("31", requests.first().url.parameters["transition"])
        assertEquals("listo", (requests.last().body as io.ktor.http.content.TextContent).text)
    }

    @Test
    fun boardsAreSearchedByName() = runTest {
        client { json("[]") }.boards(account = "acme", filter = "COMMS")

        assertEquals("/api/jira/boards", requests.single().url.encodedPath)
        assertEquals("COMMS", requests.single().url.parameters["filter"])
    }

    @Test
    fun aBoardChosenIsKeptForEveryClientAndNoneIsTheOpenIssues() = runTest {
        val daemon = client { respond("", HttpStatusCode.NoContent) }

        daemon.choose(account = "acme", board = JiraBoard(12, "COMMS DEV"))
        daemon.choose(account = "acme", board = null)

        assertEquals(listOf(HttpMethod.Post, HttpMethod.Post), requests.map { it.method })
        assertEquals("/api/jira/choice", requests.first().url.encodedPath)
        assertEquals(listOf("12", null), requests.map { it.url.parameters["board"] })
        assertEquals("COMMS DEV", requests.first().url.parameters["name"])
    }

    @Test
    fun aMoveThatLosesItsConnectionIsNotSentAgain() = runTest {
        // It may have moved already: a second one could move it twice.
        assertFailsWith<DaemonError.Unreachable> {
            client { throw IOException("unexpected end of stream") }.move(account = "acme", key = "DEITU-12", transition = "31")
        }

        assertEquals(1, requests.size)
    }

    @Test
    fun aTasksAgentSessionsAreAskedForByItsFolder() = runTest {
        val sessions = client { json("""[{"agent":"codex","id":"s-1","updatedAt":5}]""") }.sessions(task = "/u/bento-login")

        assertEquals(listOf("s-1"), sessions.map { it.id })
        assertEquals("/api/agents/sessions", requests.single().url.encodedPath)
        assertEquals("/u/bento-login", requests.single().url.parameters["task"])
    }

    @Test
    fun resumingASessionOpensATerminalAndIsSentOnce() = runTest {
        val id = client { json("""{"id":"pty-mobile-7"}""") }.resume(task = "/u/bento-login", agent = "codex", session = "s-1")

        assertEquals("pty-mobile-7", id)
        val sent = requests.single()
        assertEquals(HttpMethod.Post, sent.method)
        assertEquals(listOf("/u/bento-login", "codex", "s-1"), listOf("task", "agent", "session").map { sent.url.parameters[it] })
        // It may have opened already: a second one would open the agent twice.
        requests.clear()
        assertFailsWith<DaemonError.Unreachable> { client { throw IOException("unexpected end of stream") }.resume("/t", "codex", "s-1") }
        assertEquals(1, requests.size)
    }

    @Test
    fun closingOneNamesItInThePath() = runTest {
        client { respond("", HttpStatusCode.NoContent) }.close("pty/1")

        assertEquals(HttpMethod.Delete, requests.single().method)
        assertEquals("/api/terminals/pty%2F1", requests.single().url.encodedPath)
    }

    @Test
    fun aWrongTokenIsToldApartFromOtherFailures() = runTest {
        assertFailsWith<DaemonError.Unauthorized> { client { respond("unauthorized", HttpStatusCode.Unauthorized) }.list() }
        val failed = assertFailsWith<DaemonError.Failed> { client { respond("boom", HttpStatusCode.InternalServerError) }.list() }
        assertEquals(500, failed.status)
    }

    @Test
    fun aDaemonThatCannotBeReachedSaysSo() = runTest {
        assertFailsWith<DaemonError.Unreachable> { client { throw IllegalStateException("connection refused") }.list() }
    }

    @Test
    fun everyProjectsReviewsAreAskedForAtOnceWithTheirSums() = runTest {
        val overview = client {
            json("""{"groups":[{"project":"/u/bento","name":"bento","rows":[{"id":"7","cwd":"/u/bento","base":"main","branch":"feat/a","agents":"claude","state":"running","stage":{"index":1,"total":2,"agent":"claude"},"synthesis":false,"error":null,"started_at":1,"ended_at":null,"activity":"waiting","live":true,"actions":["stop"],"opens":"terminal","focus_terminal":"pty-review-7-0","folder":"bento-a","agent_list":["claude"]}]}],"summary":{"done":0,"total":1,"live":1}}""")
        }.overview()

        val row = overview.groups.single().rows.single()
        assertEquals("7", row.id)
        assertEquals("waiting", row.activity)
        assertEquals(listOf("stop"), row.actions)
        assertEquals(ReviewSummary(done = 0, total = 1, live = 1), overview.summary)
        assertEquals("/api/review/runs/overview", requests.single().url.encodedPath)
    }

    @Test
    fun theAgentsAReviewCanBeLaunchedWithAreTheDaemons() = runTest {
        val agents = client { json("""[{"id":"claude","label":"Claude"},{"id":"codex","label":"Codex"}]""") }.agents()

        assertEquals(listOf(ReviewAgent("claude", "Claude"), ReviewAgent("codex", "Codex")), agents)
        assertEquals("/api/review/agents", requests.single().url.encodedPath)
    }

    @Test
    fun aReviewIsStartedOnceWithWhatItCompares() = runTest {
        val started = client { json("""{"run_id":"9","fresh":true,"task":"/u/bento-a","terminals":["pty-review-9-0"],"error":null}""") }.start("/u/bento", branch = "feat/a", agents = "claude")

        assertEquals("9", started.runId)
        assertEquals(listOf("pty-review-9-0"), started.terminals)
        val request = requests.single()
        assertEquals("true", request.url.parameters["terminal"], "done by agents in terminals of the branch's task")
        assertEquals(HttpMethod.Post, request.method)
        assertEquals("/api/review/runs/start", request.url.encodedPath)
        assertEquals("feat/a", request.url.parameters["branch"])
        assertEquals("claude", request.url.parameters["agents"])
    }

    @Test
    fun followingAReviewReadsItsFramesUntilItsEnd() = runTest {
        val body = "data: {\"kind\":\"run\",\"value\":\"9\"}\n\ndata: {\"kind\":\"text\",\"value\":\"hola\"}\n\ndata: {\"kind\":\"done\"}\n\n"
        val frames = client { respond(body, HttpStatusCode.OK, headersOf("Content-Type", "text/event-stream")) }.follow("9").toList()

        assertEquals(listOf(ReviewFrame.Run("9"), ReviewFrame.Text("hola"), ReviewFrame.Done), frames)
        assertEquals("9", requests.single().url.parameters["run_id"])
    }

    @Test
    fun stoppingAReviewAsksTheDaemon() = runTest {
        client { respond("", HttpStatusCode.NoContent) }.cancel("9")

        assertEquals(HttpMethod.Post, requests.single().method)
        assertEquals("/api/review/runs/cancel", requests.single().url.encodedPath)
    }
}
