package dev.bento.mobile.domain

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The stage a review is on: which of how many, and the agent on it. */
@Serializable
data class ReviewStage(val index: Int, val total: Int, val agent: String)

/** One of the daemon's reviews (`mobile/contract/review-runs.json`): the daemon runs it on
 *  everyone's behalf and decides where it is; the app only paints it. */
@Serializable
data class ReviewRun(
    val id: String,
    val cwd: String,
    val base: String,
    /** None reviews the uncommitted changes. */
    val branch: String? = null,
    /** Comma-separated, as launched. */
    val agents: String,
    /** `queued`, `running`, `done`, `failed`, `cancelled` or `interrupted`. */
    val state: String,
    val stage: ReviewStage? = null,
    val synthesis: Boolean = false,
    val error: String? = null,
    @SerialName("started_at") val startedAt: Long,
    @SerialName("ended_at") val endedAt: Long? = null,
    /** Done by agents in terminals of the branch's task, where it goes on as a conversation. */
    @SerialName("in_terminal") val inTerminal: Boolean = false,
    /** The task it is done in, once open. */
    val task: String? = null,
    /** Its agents' terminals, one each. */
    val terminals: List<String> = emptyList(),
    /** What its agent's terminal is doing (`working`, `waiting`, `idle`), while it is open. */
    val activity: String? = null,
    /** Queued or running, as the daemon says. */
    val live: Boolean = false,
    /** What its row may offer, in order: `stop`, `relaunch`, `dismiss`. */
    val actions: List<String> = emptyList(),
    /** What tapping it shows: `terminal` or `report`. */
    val opens: String? = null,
    /** The terminal to show when it opens in one. */
    @SerialName("focus_terminal") val focusTerminal: String? = null,
    /** Its task's folder name, as Tasks shows it. */
    val folder: String? = null,
    /** The agents asked for, one by one. */
    @SerialName("agent_list") val agentList: List<String> = emptyList(),
) {
    /** Where tapping it goes, as the daemon decided: the terminal it names, else its report. */
    val destination: ReviewDestination
        get() {
            val terminal = focusTerminal
            val opensATerminal = opens == "terminal" && terminal != null
            if (!opensATerminal) return ReviewDestination.Report(id)
            return ReviewDestination.Terminal(terminal)
        }

    /** The daemon's [actions] this app knows, in its order. */
    val rowActions: List<ReviewAction>
        get() {
            val known = mutableListOf<ReviewAction>()
            for (name in actions) {
                val action = ReviewAction.of(name) ?: continue
                known += action
            }
            return known
        }

    val progress: ReviewProgress get() = progressOf(this)
}

/** Something a review's row offers, as the daemon names it. */
enum class ReviewAction(val wire: String) {
    Stop("stop"),
    Relaunch("relaunch"),
    Dismiss("dismiss"),
    ;

    companion object {
        /** None for one this app does not know yet: it is not offered. */
        fun of(name: String): ReviewAction? {
            for (action in entries) {
                if (action.wire == name) return action
            }
            return null
        }
    }
}

/** A project and its reviews, newest first (`mobile/contract/review-groups.json`): the daemon
 *  groups every project's as Tasks groups the tasks, a project without any included. */
@Serializable
data class ReviewGroup(val project: String, val name: String, val rows: List<ReviewRun>)

/** An agent a review can be launched with (`mobile/contract/review-agents.json`): [id] is
 *  what is sent, [label] what is shown. */
@Serializable
data class ReviewAgent(val id: String, val label: String)

/** The list's sums as the daemon counts them: finished of all, and those under way. */
@Serializable
data class ReviewSummary(val done: Int, val total: Int, val live: Int)

/** Every project's reviews and their sums (`mobile/contract/review-overview.json`). */
@Serializable
data class ReviewOverview(val groups: List<ReviewGroup>, val summary: ReviewSummary)

/** What a review's row says it is doing. */
sealed interface ReviewProgress {
    data object Queued : ReviewProgress

    data object Starting : ReviewProgress

    data class Stage(val index: Int, val total: Int, val agent: String) : ReviewProgress

    data object Verifying : ReviewProgress

    data object Done : ReviewProgress

    data object Failed : ReviewProgress

    data object Cancelled : ReviewProgress

    data object Interrupted : ReviewProgress

    /** A state this app does not know yet: shown as the daemon words it. */
    data class Other(val state: String) : ReviewProgress
}

private fun progressOf(run: ReviewRun): ReviewProgress = when (run.state) {
    "queued" -> ReviewProgress.Queued
    "running" -> runningProgress(run)
    "done" -> ReviewProgress.Done
    "failed" -> ReviewProgress.Failed
    "cancelled" -> ReviewProgress.Cancelled
    "interrupted" -> ReviewProgress.Interrupted
    else -> ReviewProgress.Other(run.state)
}

private fun runningProgress(run: ReviewRun): ReviewProgress {
    if (run.synthesis) return ReviewProgress.Verifying
    val stage = run.stage ?: return ReviewProgress.Starting
    return ReviewProgress.Stage(stage.index, stage.total, stage.agent)
}

/** Where a review is opened: one of its agents' terminals, or its report. */
sealed interface ReviewDestination {
    data class Terminal(val id: String) : ReviewDestination

    data class Report(val runId: String) : ReviewDestination
}

/** What starting or relaunching a review answers (`mobile/contract/review-started.json`): the
 *  review to follow, new or the same one already running; for one in terminals, its task and
 *  terminals, or why it could not start. */
@Serializable
data class ReviewStarted(
    @SerialName("run_id") val runId: String,
    val fresh: Boolean,
    val task: String? = null,
    val terminals: List<String> = emptyList(),
    val error: String? = null,
) {
    /** Where it opens: its first agent's terminal, else its report; none when it failed to start. */
    val destination: ReviewDestination?
        get() {
            if (error != null) return null
            val first = terminals.firstOrNull() ?: return ReviewDestination.Report(runId)
            return ReviewDestination.Terminal(first)
        }
}

/** One frame of a followed review: what the daemon's stream says, typed. */
sealed interface ReviewFrame {
    data class Run(val id: String) : ReviewFrame

    data class Batch(val index: Int, val total: Int, val agent: String, val label: String) : ReviewFrame

    data object Synthesis : ReviewFrame

    data class Session(val agent: String, val id: String) : ReviewFrame

    data class Tool(val text: String) : ReviewFrame

    data class Error(val text: String) : ReviewFrame

    /** The finished report: it replaces the text heard so far. */
    data class Document(val text: String) : ReviewFrame

    data class Text(val text: String) : ReviewFrame

    data object Done : ReviewFrame
}

private val lenient = Json { ignoreUnknownKeys = true }

/** A frame's JSON (`{"kind": …, "value": …}`) read; none for one this app does not know or
 *  cannot read, which is skipped rather than ending the review. */
fun reviewFrameOf(data: String): ReviewFrame? {
    val frame = runCatching { lenient.parseToJsonElement(data).jsonObject }.getOrNull() ?: return null
    val kind = (frame["kind"] as? JsonPrimitive)?.contentOrNull ?: return null
    val value = frame["value"]
    val text = (value as? JsonPrimitive)?.contentOrNull
    val fields = value as? JsonObject
    return when (kind) {
        "run" -> text?.let { ReviewFrame.Run(it) }
        "batch" -> fields?.let(::batchOf)
        "synthesis" -> ReviewFrame.Synthesis
        "session" -> fields?.let(::sessionOf)
        "tool" -> text?.let { ReviewFrame.Tool(it) }
        "error" -> text?.let { ReviewFrame.Error(it) }
        "document" -> text?.let { ReviewFrame.Document(it) }
        "text" -> text?.let { ReviewFrame.Text(it) }
        "done" -> ReviewFrame.Done
        else -> null
    }
}

private fun JsonObject.text(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

private fun batchOf(fields: JsonObject): ReviewFrame? {
    val index = fields["index"]?.jsonPrimitive?.intOrNull ?: return null
    val total = fields["total"]?.jsonPrimitive?.intOrNull ?: return null
    return ReviewFrame.Batch(index, total, fields.text("agent").orEmpty(), fields.text("label").orEmpty())
}

private fun sessionOf(fields: JsonObject): ReviewFrame? {
    val agent = fields.text("agent") ?: return null
    val id = fields.text("id") ?: return null
    return ReviewFrame.Session(agent, id)
}
