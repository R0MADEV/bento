package dev.bento.mobile.domain

import kotlinx.serialization.Serializable

/** A session an agent left on disk in a task's folder, to resume
 *  (`mobile/contract/agent-sessions.json`). */
@Serializable
data class AgentSession(
    /** `claude`, `codex` or `opencode`. */
    val agent: String,
    val id: String,
    /** When it was last written, in milliseconds since the epoch; 0 when unknown. */
    val updatedAt: Long,
)
