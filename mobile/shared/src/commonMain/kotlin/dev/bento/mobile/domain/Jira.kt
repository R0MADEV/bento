package dev.bento.mobile.domain

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** A Jira account saved on the Mac (`mobile/contract/jira-accounts.json`): its email and token
 *  never leave it. [board] is the one it was showing in any client (none: its open issues)
 *  and [opening] whether every client opens on it (`bento_jira::choice::opening`). */
@Serializable
data class JiraAccount(val id: String, val site: String, val board: JiraBoard? = null, val opening: Boolean = false)

@Serializable
data class JiraBoard(val id: Long, val name: String)

/** A board as the app draws it (`mobile/contract/jira-board.json`): its lanes, the [people]
 *  with issues on it, to filter by, and which of them is the account's user ([me]). */
@Serializable
data class JiraBoardView(val lanes: List<JiraLane>, val people: List<JiraPerson> = emptyList(), val me: String? = null)

@Serializable
data class JiraPerson(val id: String, val name: String, val avatar: String = "")

/** A column of a board with its issues, in board order (`mobile/contract/jira-board.json`). A
 *  board's own column has its [name]; otherwise the lane is a status [category] (`todo`,
 *  `inProgress`, `done`), which the app words. */
@Serializable
data class JiraLane(val name: String, val category: String? = null, val issues: List<JiraIssue>)

@Serializable
data class JiraIssue(
    val key: String,
    val summary: String,
    val status: String,
    val statusId: String = "",
    val statusCategory: String = "",
    @SerialName("type") val kind: String = "",
    val assignee: String = "",
    val assigneeId: String = "",
    val assigneeAvatar: String = "",
)

/** An opened issue (`mobile/contract/jira-issue.json`): its text in markdown, the daemon's
 *  rendering of Jira's own markup, and the states it can move to. */
@Serializable
data class JiraIssueView(
    val key: String,
    val summary: String,
    val status: String,
    val statusCategory: String,
    val url: String = "",
    val assignee: String = "",
    val reporter: String = "",
    val priority: String = "",
    val sprint: String = "",
    val estimate: String = "",
    val description: String = "",
    val comments: List<JiraComment> = emptyList(),
    val transitions: List<JiraTransition> = emptyList(),
)

@Serializable
data class JiraComment(val author: String, val created: String, val body: String)

/** A move the issue can make, to the state [toName]. */
@Serializable
data class JiraTransition(val id: String, val name: String, val toId: String, val toName: String, val toCategory: String)
