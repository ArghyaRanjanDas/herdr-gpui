package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonContentPolymorphicSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/**
 * One step from one transcript to the next (`sheprd_chat_protocol::Change`).
 */
@Serializable(with = Change.Serializer::class)
sealed class Change {
    @Serializable data class Push(val entry: Entry) : Change()
    @Serializable data class Append(val id: Long, val text: String) : Change()
    @Serializable data class Replace(val entry: Entry) : Change()
    @Serializable data class Truncate(val before: Long) : Change()
    @Serializable data class Status(val status: TranscriptStatus) : Change()
    @Serializable data class PermissionAsked(val permission: Permission) : Change()
    @Serializable data class PermissionResolved(val id: Long) : Change()
    @Serializable data class Plan(val plan: List<PlanEntry>) : Change()
    @Serializable data class ModesChange(val modes: Modes? = null) : Change()
    @Serializable data class CurrentMode(val id: String) : Change()
    @Serializable data class Options(val options: List<ConfigOption>) : Change()
    @Serializable data class TurnChange(val turn: Turn? = null) : Change()
    @Serializable data class Queue(val queued: List<Queued>) : Change()
    @Serializable data class Clients(val count: Int) : Change()
    @Serializable data class Session(val session: SessionInfo? = null) : Change()
    @Serializable data class Commands(val commands: List<SlashCommand>) : Change()
    @Serializable data class UsageChange(val usage: Usage? = null) : Change()
    @Serializable data class AutoAccept(val on: Boolean) : Change()
    @Serializable data class Activity(val activity: AgentActivity) : Change()
    @Serializable data class HarnessesChange(val harnesses: Harnesses? = null) : Change()
    @Serializable data class PullRequest(@SerialName("pull_request") val pullRequest: ChatPullRequest) : Change()
    @Serializable data class BriefChange(val brief: Brief) : Change()

    object Serializer : JsonContentPolymorphicSerializer<Change>(Change::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (val kind = element.jsonObject["change"]?.jsonPrimitive?.content) {
                "push" -> Push.serializer()
                "append" -> Append.serializer()
                "replace" -> Replace.serializer()
                "truncate" -> Truncate.serializer()
                "status" -> Status.serializer()
                "permission_asked" -> PermissionAsked.serializer()
                "permission_resolved" -> PermissionResolved.serializer()
                "plan" -> Plan.serializer()
                "modes" -> ModesChange.serializer()
                "current_mode" -> CurrentMode.serializer()
                "options" -> Options.serializer()
                "turn" -> TurnChange.serializer()
                "queue" -> Queue.serializer()
                "clients" -> Clients.serializer()
                "session" -> Session.serializer()
                "commands" -> Commands.serializer()
                "usage" -> UsageChange.serializer()
                "auto_accept" -> AutoAccept.serializer()
                "activity" -> Activity.serializer()
                "harnesses" -> HarnessesChange.serializer()
                "pull_request" -> PullRequest.serializer()
                "brief" -> BriefChange.serializer()
                else -> throw IllegalArgumentException("Unknown change type: $kind")
            }
    }
}

/** Named identically to the Rust reducer's errors in the shared fixtures. */
enum class ChangeErrorKind(val wire: String) {
    QUESTION_ANSWERS_LIMIT("question_answers_limit"),
    ENTRY_ORDER("entry_order"),
    UNKNOWN_ENTRY("unknown_entry"),
    NOT_TEXT("not_text"),
    DUPLICATE_PERMISSION("duplicate_permission"),
    UNKNOWN_PERMISSION("unknown_permission"),
    NO_MODES("no_modes"),
    ACTIVITY_LIMIT("activity_limit"),
    ACTIVITY_TEXT("activity_text"),
    PULL_REQUEST("pull_request"),
    PULL_REQUEST_LIMIT("pull_request_limit"),
    BRIEF_LIMIT("brief_limit"),
    NOT_PROMPT("not_prompt"),
}

class ChangeException(val kind: ChangeErrorKind) : Exception("Transcript change rejected: ${kind.wire}")

/**
 * Pure immutable reducer matching `sheprd_chat_protocol::Transcript::apply` and `Change.swift`.
 * Returns the updated [Transcript], or throws [ChangeException] leaving the receiver untouched.
 */
fun Transcript.applyChange(change: Change): Transcript {
    val entryToCheck = when (change) {
        is Change.Push -> change.entry
        is Change.Replace -> change.entry
        else -> null
    }
    if (entryToCheck != null && entryToCheck.kind is EntryKind.NoticeEntry) {
        if (!QuestionAnswer.valid(entryToCheck.kind.answers)) {
            throw ChangeException(ChangeErrorKind.QUESTION_ANSWERS_LIMIT)
        }
    }

    return when (change) {
        is Change.Push -> {
            val last = entries.lastOrNull()?.id
            if (last != null && change.entry.id <= last) throw ChangeException(ChangeErrorKind.ENTRY_ORDER)
            copy(entries = entries + change.entry)
        }

        is Change.Append -> {
            val idx = positionOf(change.id) ?: throw ChangeException(ChangeErrorKind.UNKNOWN_ENTRY)
            val appended = entries[idx].kind.appending(change.text) ?: throw ChangeException(ChangeErrorKind.NOT_TEXT)
            val updated = entries.toMutableList().apply { set(idx, this[idx].copy(kind = appended)) }
            copy(entries = updated)
        }

        is Change.Replace -> {
            val idx = positionOf(change.entry.id) ?: throw ChangeException(ChangeErrorKind.UNKNOWN_ENTRY)
            val updated = entries.toMutableList().apply { set(idx, change.entry) }
            copy(entries = updated)
        }

        is Change.Truncate -> {
            val keep = entries.indexOfFirst { it.id >= change.before }.let { if (it < 0) entries.size else it }
            val newEntries = if (keep > 0) entries.drop(keep) else entries
            val newBriefs = briefs.filterNot { it.entry < change.before }
            copy(entries = newEntries, truncated = truncated || keep > 0, briefs = newBriefs)
        }

        is Change.Status -> copy(status = change.status)

        is Change.PermissionAsked -> {
            if (permissions.any { it.id == change.permission.id }) {
                throw ChangeException(ChangeErrorKind.DUPLICATE_PERMISSION)
            }
            copy(permissions = permissions + change.permission)
        }

        is Change.PermissionResolved -> {
            val idx = permissions.indexOfFirst { it.id == change.id }
            if (idx < 0) throw ChangeException(ChangeErrorKind.UNKNOWN_PERMISSION)
            copy(permissions = permissions.toMutableList().apply { removeAt(idx) })
        }

        is Change.Plan -> copy(plan = change.plan)
        is Change.ModesChange -> copy(modes = change.modes)
        is Change.CurrentMode -> {
            val currentModes = modes ?: throw ChangeException(ChangeErrorKind.NO_MODES)
            copy(modes = currentModes.copy(current = change.id))
        }

        is Change.Options -> copy(options = change.options)
        is Change.TurnChange -> copy(turn = change.turn)
        is Change.Queue -> copy(queued = change.queued)
        is Change.Clients -> copy(clients = change.count)
        is Change.Session -> copy(session = change.session)
        is Change.Commands -> copy(commands = change.commands)
        is Change.UsageChange -> copy(usage = change.usage)
        is Change.AutoAccept -> copy(autoAccept = change.on)
        is Change.Activity -> recordActivity(change.activity)
        is Change.HarnessesChange -> copy(harnesses = change.harnesses)
        is Change.PullRequest -> recordPullRequest(change.pullRequest)
        is Change.BriefChange -> recordBrief(change.brief)
    }
}

private fun Transcript.recordActivity(activity: AgentActivity): Transcript {
    if (!activity.fits) throw ChangeException(ChangeErrorKind.ACTIVITY_TEXT)
    val updated = activities.toMutableList()
    val existing = updated.indexOfFirst { it.callId == activity.callId }
    if (existing >= 0) {
        updated[existing] = activity
        return copy(activities = updated)
    }
    if (updated.size >= AgentActivity.LIMIT) {
        val endedIdx = updated.indexOfFirst { !it.isRunning }
        if (endedIdx < 0) throw ChangeException(ChangeErrorKind.ACTIVITY_LIMIT)
        updated.removeAt(endedIdx)
    }
    updated.add(activity)
    return copy(activities = updated)
}

private fun Transcript.recordPullRequest(pull: ChatPullRequest): Transcript {
    if (pull.number <= 0 || pull.ownerAndName == null || pull.actions.toSet().size != pull.actions.size) {
        throw ChangeException(ChangeErrorKind.PULL_REQUEST)
    }
    val updated = pullRequests.toMutableList()
    val existing = updated.indexOfFirst { it.isSameAs(pull) }
    if (existing >= 0) {
        val merged = updated[existing].actions.toMutableList()
        for (action in pull.actions) {
            if (action !in merged) merged.add(action)
        }
        updated[existing] = updated[existing].copy(actions = merged)
        return copy(pullRequests = updated)
    }
    if (updated.size >= ChatPullRequest.LIMIT) throw ChangeException(ChangeErrorKind.PULL_REQUEST_LIMIT)
    updated.add(pull)
    return copy(pullRequests = updated)
}

private fun Transcript.recordBrief(brief: Brief): Transcript {
    val target = entry(brief.entry)
    if (target == null || target.kind !is EntryKind.User) throw ChangeException(ChangeErrorKind.NOT_PROMPT)
    val updated = briefs.toMutableList()
    val existing = updated.indexOfFirst { it.entry == brief.entry }
    if (existing >= 0) {
        updated[existing] = brief
        return copy(briefs = updated)
    }
    if (updated.size >= Brief.LIMIT) throw ChangeException(ChangeErrorKind.BRIEF_LIMIT)
    updated.add(brief)
    return copy(briefs = updated)
}
