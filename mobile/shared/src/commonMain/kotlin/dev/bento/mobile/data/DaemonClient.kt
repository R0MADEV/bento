package dev.bento.mobile.data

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
import dev.bento.mobile.domain.ReviewAgent
import dev.bento.mobile.domain.ReviewFrame
import dev.bento.mobile.domain.ReviewOverview
import dev.bento.mobile.domain.ReviewStarted
import dev.bento.mobile.domain.Reviews
import dev.bento.mobile.domain.reviewFrameOf
import dev.bento.mobile.domain.TaskChange
import dev.bento.mobile.domain.TaskProject
import dev.bento.mobile.domain.Tasks
import dev.bento.mobile.domain.Terminal
import dev.bento.mobile.domain.TerminalConnector
import dev.bento.mobile.domain.TerminalLink
import dev.bento.mobile.domain.Terminals
import io.ktor.client.HttpClient
import io.ktor.client.HttpClientConfig
import io.ktor.client.call.body
import io.ktor.client.engine.HttpClientEngine
import io.ktor.client.plugins.HttpTimeout
import io.ktor.client.plugins.HttpTimeoutConfig
import io.ktor.client.plugins.timeout
import io.ktor.client.plugins.contentnegotiation.ContentNegotiation
import io.ktor.client.plugins.websocket.WebSockets
import io.ktor.client.plugins.websocket.webSocketSession
import io.ktor.client.request.HttpRequestBuilder
import io.ktor.client.request.delete
import io.ktor.client.request.get
import io.ktor.client.request.parameter
import io.ktor.client.request.post
import io.ktor.client.request.prepareGet
import io.ktor.client.request.setBody
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.http.ContentType
import io.ktor.http.HttpStatusCode
import io.ktor.http.content.TextContent
import io.ktor.http.encodeURLParameter
import io.ktor.http.isSuccess
import io.ktor.serialization.kotlinx.json.json
import io.ktor.utils.io.readLine
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** The answer to opening a terminal (`mobile/contract/opened.json`). */
@Serializable
internal data class Opened(val id: String)

private const val CONNECT_TIMEOUT_MS = 8_000L
private const val SOCKET_PING_EVERY_MS = 30_000L

/** Whether the daemon at [pairing] answers to it, by asking once for its terminals; the
 *  client that asks is let go after, whatever the answer. */
suspend fun reaches(pairing: Pairing, engine: HttpClientEngine? = null) {
    val client = DaemonClient(pairing, engine)
    try {
        client.list()
    } finally {
        client.close()
    }
}

/** The daemon's HTTP API and terminal sockets, as the [Terminals] and [TerminalConnector]
 *  the screens use. The engine is the platform's unless one is given (the tests'). */
class DaemonClient(private val pairing: Pairing, engine: HttpClientEngine? = null) : Terminals, Tasks, Agents, Jira, Reviews, TerminalConnector {
    private val http: HttpClient = if (engine == null) HttpClient { defaults() } else HttpClient(engine) { defaults() }

    override suspend fun list(task: String?): List<Terminal> = callAgain { get(api("terminals")) { auth(); parameter("task", task) } }.body()

    override suspend fun open(task: String?): String = call { post(api("terminals")) { auth(); parameter("task", task) } }.body<Opened>().id

    override suspend fun projects(): List<TaskProject> = callAgain { get(api("tasks")) { auth() } }.body()

    override suspend fun changes(task: String): List<TaskChange> =
        callAgain { get(api("tasks/changes")) { auth(); parameter("task", task) } }.body()

    override suspend fun fileDiff(task: String, path: String): List<DiffLine> =
        callAgain { get(api("tasks/changes/file")) { auth(); parameter("task", task); parameter("path", path) } }.body()

    override suspend fun sessions(task: String): List<AgentSession> =
        callAgain { get(api("agents/sessions")) { auth(); parameter("task", task) } }.body()

    // Sent once: one lost on the way may have opened the agent already.
    override suspend fun resume(task: String, agent: String, session: String): String = call {
        post(api("agents/resume")) {
            auth()
            parameter("task", task)
            parameter("agent", agent)
            parameter("session", session)
        }
    }.body<Opened>().id

    override suspend fun close(id: String) {
        callAgain { delete(api("terminals/${id.encodeURLParameter()}")) { auth() } }
    }

    override suspend fun accounts(): List<JiraAccount> = callAgain { get(api("jira/accounts")) { auth() } }.body()

    override suspend fun boards(account: String, filter: String): List<JiraBoard> =
        callAgain { get(api("jira/boards")) { auth(); parameter("account", account); parameter("filter", filter.ifBlank { null }) } }.body()

    override suspend fun board(account: String, board: Long?, assignee: String?): JiraBoardView = callAgain {
        get(api("jira/board")) {
            auth()
            parameter("account", account)
            parameter("board", board)
            parameter("assignee", assignee)
        }
    }.body()

    // Saying the same choice twice keeps the same: it can be sent again.
    override suspend fun choose(account: String, board: JiraBoard?) {
        callAgain { post(api("jira/choice")) { auth(); parameter("account", account); parameter("board", board?.id); parameter("name", board?.name) } }
    }

    override suspend fun issue(account: String, key: String): JiraIssueView =
        callAgain { get(api("jira/issue")) { auth(); parameter("account", account); parameter("key", key) } }.body()

    // Writes are sent once: one lost on the way may have been done already.
    override suspend fun move(account: String, key: String, transition: String) {
        call { post(api("jira/transition")) { auth(); parameter("account", account); parameter("key", key); parameter("transition", transition) } }
    }

    override suspend fun comment(account: String, key: String, text: String) {
        call {
            post(api("jira/comment")) {
                auth()
                parameter("account", account)
                parameter("key", key)
                setBody(TextContent(text, ContentType.Text.Plain))
            }
        }
    }

    override suspend fun overview(): ReviewOverview = callAgain { get(api("review/runs/overview")) { auth() } }.body()

    override suspend fun agents(): List<ReviewAgent> = callAgain { get(api("review/agents")) { auth() } }.body()

    override suspend fun branches(cwd: String): List<String> = callAgain { get(api("review/branches")) { auth(); parameter("cwd", cwd) } }.body()

    // Sent once: one lost on the way may have launched the agents already.
    override suspend fun start(cwd: String, branch: String?, agents: String): ReviewStarted = call {
        post(api("review/runs/start")) {
            auth()
            parameter("cwd", cwd)
            parameter("branch", branch)
            parameter("agents", agents)
            // Done by agents in terminals of the branch's task, as the desktop's.
            parameter("terminal", "true")
        }
    }.body()

    override suspend fun cancel(id: String) {
        callAgain { post(api("review/runs/cancel")) { auth(); parameter("run_id", id) } }
    }

    override suspend fun relaunch(id: String): ReviewStarted = call { post(api("review/runs/relaunch")) { auth(); parameter("run_id", id) } }.body()

    override suspend fun dismiss(id: String) {
        callAgain { post(api("review/runs/dismiss")) { auth(); parameter("run_id", id) } }
    }

    /** The review's server-sent events, one frame per `data:` line. An agent can be silent
     *  for minutes while it reads, so the stream waits as long as the review lasts. */
    override fun follow(id: String): Flow<ReviewFrame> = channelFlow {
        val request = http.prepareGet(api("review/runs/follow")) {
            auth()
            parameter("run_id", id)
            timeout {
                requestTimeoutMillis = HttpTimeoutConfig.INFINITE_TIMEOUT_MS
                socketTimeoutMillis = HttpTimeoutConfig.INFINITE_TIMEOUT_MS
            }
        }
        // Sent from a channel, so what goes wrong on the way is the daemon's to say and
        // nothing the screen does with a frame is taken for it.
        streaming {
            request.execute { response ->
                if (response.status == HttpStatusCode.Unauthorized) throw DaemonError.Unauthorized()
                if (!response.status.isSuccess()) throw DaemonError.Failed(response.status.value)
                val channel = response.bodyAsChannel()
                while (true) {
                    val line = channel.readLine() ?: break
                    if (!line.startsWith("data: ")) continue
                    val frame = reviewFrameOf(line.removePrefix("data: ")) ?: continue
                    send(frame)
                    if (frame == ReviewFrame.Done) break
                }
            }
        }
    }

    /** [block], with a failure to reach the daemon told as one; its own refusals pass. */
    private suspend fun streaming(block: suspend () -> Unit) = try {
        block()
    } catch (cancelled: CancellationException) {
        throw cancelled
    } catch (refused: DaemonError) {
        throw refused
    } catch (failure: Exception) {
        throw DaemonError.Unreachable(failure)
    }

    /** Lets go of the connections; the client is not used after. */
    fun close() = http.close()

    override suspend fun connect(id: String): TerminalLink {
        val session = reaching { http.webSocketSession(pairing.socketUrl(id)) }
        return SocketLink(session)
    }

    private fun api(path: String) = "${pairing.baseUrl}/api/$path"

    private fun HttpRequestBuilder.auth() = parameter("token", pairing.token)

    /** Sends a request and turns what can go wrong into a [DaemonError]. */
    private suspend fun call(request: suspend HttpClient.() -> HttpResponse): HttpResponse {
        val response = reaching { http.request() }
        if (response.status == HttpStatusCode.Unauthorized) throw DaemonError.Unauthorized()
        if (!response.status.isSuccess()) throw DaemonError.Failed(response.status.value)
        return response
    }

    /** [call] for a request that does the same however many times it arrives: a connection
     *  kept alive while the app sat idle can be dead by the next request, so one lost on the
     *  way is sent once more, on a new one. Opening a terminal is not such a request. */
    private suspend fun callAgain(request: suspend HttpClient.() -> HttpResponse): HttpResponse = try {
        call(request)
    } catch (_: DaemonError.Unreachable) {
        call(request)
    }

    private suspend fun <T> reaching(block: suspend () -> T): T = try {
        block()
    } catch (cancelled: CancellationException) {
        throw cancelled
    } catch (failure: Exception) {
        throw DaemonError.Unreachable(failure)
    }

    private fun HttpClientConfig<*>.defaults() {
        // Tolerant at run time: a field the daemon adds later must not break an older app.
        // The contract test is the strict one.
        install(ContentNegotiation) { json(Json { ignoreUnknownKeys = true }) }
        // Pinged now and then: a phone that slept or changed network kept a
        // half-dead socket that looked connected and never reconnected.
        install(WebSockets) { pingIntervalMillis = SOCKET_PING_EVERY_MS }
        install(HttpTimeout) { connectTimeoutMillis = CONNECT_TIMEOUT_MS }
    }
}
