package dev.bento.mobile.domain

import kotlinx.serialization.Serializable

/** A project of the Tasks panel and its tasks, as the daemon lists them (`mobile/contract/tasks.json`). */
@Serializable
data class TaskProject(val repo: String, val name: String, val tasks: List<Task>)

/** A task: a worktree of the project, with the badges its row carries. */
@Serializable
data class Task(
    val path: String,
    val branch: String? = null,
    val isMain: Boolean,
    /** Whether a container of its stack is running. */
    val running: Boolean,
    val badges: List<TaskBadge>,
    /** The agents at work in it, to go straight into one. */
    val agents: List<TaskAgent> = emptyList(),
)

/** An agent at work in a task: its terminal, and what it is doing as the core says. */
@Serializable
data class TaskAgent(
    val id: String,
    val agent: String,
    /** `working`, `waiting` or `idle`. */
    val activity: String,
    /** `bell` (it rang) or `waiting` (it went quiet mid-work); none when it does not call. */
    val attention: String? = null,
    /** How loud its chip is: `calling`, `waiting`, `working` or `quiet` (`bento_core::activity::tone`). */
    val tone: String = "quiet",
)

/** A badge, worked out by the daemon; the app only words it. A [kind] it does not know
 *  yet is left unpainted rather than failing the list. */
@Serializable
data class TaskBadge(
    val kind: String,
    val ahead: Int = 0,
    val behind: Int = 0,
    val count: Int = 0,
    /** A stopped rebase's step, when git says how far it went. */
    val current: Int? = null,
    val total: Int? = null,
    /** The pull request: its state (`OPEN`, `DRAFT`, `MERGED`, `CLOSED`), its checks,
     *  and whether something asks for the user (failing checks, a conflict). */
    val state: String = "",
    val failed: Int = 0,
    val pending: Int = 0,
    /** What the pull request's badge says first (`failed`, `pending`, `state`): the core's call. */
    val headline: String = "state",
    val attention: Boolean = false,
)

/** A file the task changed and has not committed (`mobile/contract/task-changes.json`). Its
 *  lines are asked for apart, when it is unfolded. */
@Serializable
data class TaskChange(
    val path: String,
    /** `untracked`, `staged + modified`, `staged` or `unstaged`. */
    val state: String,
    val added: Int,
    val removed: Int,
)

/** One line of a diff (`mobile/contract/task-file.json`), numbered by the daemon as every client numbers it: a removed line
 *  has no [newNo], an added one no [oldNo]. [kind] is `hunk`, `context`, `added` or `removed`;
 *  [tokens] is its code cut by kind, to colour (none on a hunk line). */
@Serializable
data class DiffLine(
    val kind: String,
    val oldNo: Int? = null,
    val newNo: Int? = null,
    val text: String,
    val tokens: List<CodeToken> = emptyList(),
)

/** A piece of a line of code and what it is: `keyword`, `string`, `comment`, `number`,
 *  `title` (a function's, type's or tag's name) or `plain`. */
@Serializable
data class CodeToken(val kind: String, val text: String)
