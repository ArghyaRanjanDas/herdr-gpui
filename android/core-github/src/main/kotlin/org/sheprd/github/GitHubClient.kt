package org.sheprd.github

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.Home
import org.sheprd.model.SheprdJson
import java.util.concurrent.TimeUnit

/**
 * Direct GitHub GraphQL/REST pull request client, Device Flow sign-in, leased tokens,
 * filtering, sorting, and search (`ios/SheprdRemoteCore/Sources/SheprdGitHub/`).
 */
@Serializable
data class GitHubPullSummary(
    val host: String = "github.com",
    val owner: String,
    val repo: String,
    val number: Long,
    val title: String,
    val url: String,
    val author: String = "",
    val branch: String = "",
    val draft: Boolean = false,
    val state: String = "OPEN",
    val tone: Home.PullRequest.Tone = Home.PullRequest.Tone.WAITING,
    val additions: Int = 0,
    val deletions: Int = 0,
    val commentsCount: Int = 0,
    val updatedAt: String = "",
    val createdAt: String = "",
) {
    val id: String get() = "$host/$owner/$repo#$number"
    val fullRepo: String get() = "$owner/$repo"
}

@Serializable
data class PullRequestLists(
    val mine: List<GitHubPullSummary> = emptyList(),
    val reviewRequested: List<GitHubPullSummary> = emptyList(),
    val mineTotal: Int = mine.size,
    val reviewRequestedTotal: Int = reviewRequested.size,
) {
    val owners: List<String>
        get() = (mine + reviewRequested).map { it.owner }.distinct().sortedBy { it.lowercase() }

    fun filtered(filter: PullRequestFilter): PullRequestLists {
        fun match(pr: GitHubPullSummary): Boolean {
            if (filter.owner != null && !pr.owner.equals(filter.owner, ignoreCase = true)) return false
            if (!filter.includeDrafts && pr.draft) return false
            if (filter.onlyFailing && pr.tone != Home.PullRequest.Tone.ATTENTION) return false
            return true
        }
        return copy(mine = mine.filter(::match), reviewRequested = reviewRequested.filter(::match))
    }

    fun matching(query: String): PullRequestLists {
        val q = query.trim().lowercase()
        if (q.isEmpty()) return this
        fun hit(pr: GitHubPullSummary): Boolean =
            q in pr.title.lowercase() ||
                q in pr.fullRepo.lowercase() ||
                q in pr.author.lowercase() ||
                q in pr.branch.lowercase() ||
                q == "#${pr.number}" ||
                q == pr.number.toString()
        return copy(mine = mine.filter(::hit), reviewRequested = reviewRequested.filter(::hit))
    }

    fun sorted(sort: PullRequestSort): PullRequestLists {
        val cmp: Comparator<GitHubPullSummary> = when (sort) {
            PullRequestSort.UPDATED -> compareByDescending { it.updatedAt }
            PullRequestSort.CREATED -> compareByDescending { it.createdAt }
            PullRequestSort.REPOSITORY -> compareBy<GitHubPullSummary> { it.fullRepo.lowercase() }.thenByDescending { it.number }
            PullRequestSort.ATTENTION -> compareBy<GitHubPullSummary> { toneRank(it.tone) }.thenByDescending { it.updatedAt }
        }
        return copy(mine = mine.sortedWith(cmp), reviewRequested = reviewRequested.sortedWith(cmp))
    }

    companion object {
        private fun toneRank(t: Home.PullRequest.Tone): Int = when (t) {
            Home.PullRequest.Tone.ATTENTION -> 0
            Home.PullRequest.Tone.HELD -> 1
            Home.PullRequest.Tone.WAITING -> 2
            Home.PullRequest.Tone.READY -> 3
            Home.PullRequest.Tone.QUEUED -> 4
            Home.PullRequest.Tone.OTHER -> 5
            Home.PullRequest.Tone.MERGED -> 6
        }
    }
}

@Serializable
data class PullRequestFilter(
    val owner: String? = null,
    val includeDrafts: Boolean = true,
    val onlyFailing: Boolean = false,
) {
    val active: Boolean get() = owner != null || !includeDrafts || onlyFailing
}

enum class PullRequestSort(val label: String) {
    UPDATED("Recently Updated"),
    ATTENTION("Needs Attention"),
    CREATED("Newest"),
    REPOSITORY("Repository"),
}

@Serializable
data class PullRequestComment(
    val id: String,
    val author: String,
    val body: String,
    val createdAt: String,
    val isReview: Boolean = false,
    val reviewState: String? = null,
)

@Serializable
data class PullRequestCheckItem(
    val name: String,
    val status: String,
    val conclusion: String? = null,
    val url: String? = null,
)

@Serializable
data class PullRequestDetail(
    val summary: GitHubPullSummary,
    val body: String = "",
    val baseBranch: String = "main",
    val headBranch: String = "",
    val mergeable: String = "UNKNOWN",
    val reviewDecision: String? = null,
    val comments: List<PullRequestComment> = emptyList(),
    val checks: List<PullRequestCheckItem> = emptyList(),
    val changedFiles: Int = 0,
)

@Serializable
data class DeviceFlowStart(
    @SerialName("device_code") val deviceCode: String,
    @SerialName("user_code") val userCode: String,
    @SerialName("verification_uri") val verificationUri: String,
    @SerialName("expires_in") val expiresIn: Int = 900,
    val interval: Int = 5,
)

@Serializable
data class LeaseAnswer(
    val token: String,
    val login: String? = null,
    @SerialName("expires_ms") val expiresMs: Long? = null,
)

/** Direct GitHub GraphQL & REST client matching `SheprdGitHub`. */
class GitHubClient(
    private val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .build(),
) {
    suspend fun fetchPullLists(token: String, host: String = "github.com"): PullRequestLists =
        withContext(Dispatchers.IO) {
            val query = """
                query {
                  mine: search(query: "is:pr is:open author:@me sort:updated-desc", type: ISSUE, first: 40) {
                    issueCount
                    nodes { ...PrFields }
                  }
                  requested: search(query: "is:pr is:open review-requested:@me sort:updated-desc", type: ISSUE, first: 40) {
                    issueCount
                    nodes { ...PrFields }
                  }
                }
                fragment PrFields on PullRequest {
                  number title url isDraft state additions deletions updatedAt createdAt headRefName
                  author { login }
                  repository { name owner { login } }
                  comments { totalCount }
                  reviewDecision
                  mergeStateStatus
                  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
                }
            """.trimIndent()

            val root = graphql(host, token, query)
            val data = root["data"]?.jsonObject ?: return@withContext PullRequestLists()
            val mineObj = data["mine"]?.jsonObject
            val reqObj = data["requested"]?.jsonObject
            PullRequestLists(
                mine = parseNodes(mineObj?.get("nodes")?.jsonArray, host),
                reviewRequested = parseNodes(reqObj?.get("nodes")?.jsonArray, host),
                mineTotal = mineObj?.get("issueCount")?.jsonPrimitive?.intOrNull ?: 0,
                reviewRequestedTotal = reqObj?.get("issueCount")?.jsonPrimitive?.intOrNull ?: 0,
            )
        }

    suspend fun fetchPullDetail(
        token: String,
        host: String,
        owner: String,
        repo: String,
        number: Long,
    ): PullRequestDetail = withContext(Dispatchers.IO) {
        val query = """
            query(${"$"}owner: String!, ${"$"}repo: String!, ${"$"}number: Int!) {
              repository(owner: ${"$"}owner, name: ${"$"}repo) {
                pullRequest(number: ${"$"}number) {
                  number title url body isDraft state additions deletions changedFiles updatedAt createdAt
                  baseRefName headRefName mergeable reviewDecision mergeStateStatus
                  author { login }
                  comments(last: 30) {
                    totalCount
                    nodes { id body createdAt author { login } }
                  }
                  reviews(last: 20) {
                    nodes { id body state createdAt author { login } }
                  }
                  commits(last: 1) {
                    nodes {
                      commit {
                        statusCheckRollup {
                          state
                          contexts(first: 40) {
                            nodes {
                              ... on CheckRun { name status conclusion detailsUrl }
                              ... on StatusContext { context state targetUrl }
                            }
                          }
                        }
                      }
                    }
                  }
                }
              }
            }
        """.trimIndent()
        val vars = buildJsonObject {
            put("owner", owner)
            put("repo", repo)
            put("number", number)
        }
        val root = graphql(host, token, query, vars)
        val pr = root["data"]?.jsonObject?.get("repository")?.jsonObject?.get("pullRequest")?.jsonObject
            ?: error("Pull request not found")
        val summary = parsePrNode(pr, host, owner, repo)
        val comments = mutableListOf<PullRequestComment>()
        pr["comments"]?.jsonObject?.get("nodes")?.jsonArray?.forEach { node ->
            val obj = node.jsonObject
            comments.add(
                PullRequestComment(
                    id = obj["id"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                    author = obj["author"]?.jsonObject?.get("login")?.jsonPrimitive?.contentOrNull ?: "ghost",
                    body = obj["body"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                    createdAt = obj["createdAt"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                ),
            )
        }
        pr["reviews"]?.jsonObject?.get("nodes")?.jsonArray?.forEach { node ->
            val obj = node.jsonObject
            val body = obj["body"]?.jsonPrimitive?.contentOrNull.orEmpty()
            val state = obj["state"]?.jsonPrimitive?.contentOrNull
            if (body.isNotBlank() || state in setOf("APPROVED", "CHANGES_REQUESTED")) {
                comments.add(
                    PullRequestComment(
                        id = obj["id"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                        author = obj["author"]?.jsonObject?.get("login")?.jsonPrimitive?.contentOrNull ?: "ghost",
                        body = body.ifBlank { state.orEmpty() },
                        createdAt = obj["createdAt"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                        isReview = true,
                        reviewState = state,
                    ),
                )
            }
        }
        val checks = mutableListOf<PullRequestCheckItem>()
        val rollup = pr["commits"]?.jsonObject?.get("nodes")?.jsonArray?.firstOrNull()
            ?.jsonObject?.get("commit")?.jsonObject?.get("statusCheckRollup")?.jsonObject
        rollup?.get("contexts")?.jsonObject?.get("nodes")?.jsonArray?.forEach { node ->
            val obj = node.jsonObject
            val name = obj["name"]?.jsonPrimitive?.contentOrNull
                ?: obj["context"]?.jsonPrimitive?.contentOrNull
                ?: return@forEach
            val status = obj["status"]?.jsonPrimitive?.contentOrNull
                ?: obj["state"]?.jsonPrimitive?.contentOrNull
                ?: "PENDING"
            val conclusion = obj["conclusion"]?.jsonPrimitive?.contentOrNull
                ?: obj["state"]?.jsonPrimitive?.contentOrNull
            val url = obj["detailsUrl"]?.jsonPrimitive?.contentOrNull
                ?: obj["targetUrl"]?.jsonPrimitive?.contentOrNull
            checks.add(PullRequestCheckItem(name, status, conclusion, url))
        }
        PullRequestDetail(
            summary = summary,
            body = pr["body"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            baseBranch = pr["baseRefName"]?.jsonPrimitive?.contentOrNull ?: "main",
            headBranch = pr["headRefName"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            mergeable = pr["mergeable"]?.jsonPrimitive?.contentOrNull ?: "UNKNOWN",
            reviewDecision = pr["reviewDecision"]?.jsonPrimitive?.contentOrNull,
            comments = comments.sortedBy { it.createdAt },
            checks = checks,
            changedFiles = pr["changedFiles"]?.jsonPrimitive?.intOrNull ?: 0,
        )
    }

    suspend fun startDeviceFlow(clientId: String, host: String = "github.com"): DeviceFlowStart =
        withContext(Dispatchers.IO) {
            val form = FormBody.Builder()
                .add("client_id", clientId)
                .add("scope", "repo read:org read:user")
                .build()
            val req = Request.Builder()
                .url("https://$host/login/device/code")
                .header("Accept", "application/json")
                .post(form)
                .build()
            http.newCall(req).execute().use { res ->
                val body = res.body?.string().orEmpty()
                if (!res.isSuccessful) error("GitHub device flow failed (${res.code}): $body")
                SheprdJson.decodeFromString(body)
            }
        }

    private fun graphql(host: String, token: String, query: String, variables: JsonObject? = null): JsonObject {
        val url = if (host.equals("github.com", ignoreCase = true)) {
            "https://api.github.com/graphql"
        } else {
            "https://$host/api/graphql"
        }
        val payload = buildJsonObject {
            put("query", query)
            if (variables != null) put("variables", variables)
        }
        val req = Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/json")
            .post(payload.toString().toRequestBody("application/json".toMediaType()))
            .build()
        http.newCall(req).execute().use { res ->
            val text = res.body?.string().orEmpty()
            if (!res.isSuccessful) error("GitHub GraphQL error (${res.code}): $text")
            return SheprdJson.parseToJsonElement(text).jsonObject
        }
    }

    private fun parseNodes(nodes: JsonArray?, host: String): List<GitHubPullSummary> {
        if (nodes == null) return emptyList()
        return nodes.mapNotNull { el ->
            val obj = el as? JsonObject ?: return@mapNotNull null
            val repoObj = obj["repository"]?.jsonObject ?: return@mapNotNull null
            val owner = repoObj["owner"]?.jsonObject?.get("login")?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
            val repo = repoObj["name"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
            parsePrNode(obj, host, owner, repo)
        }
    }

    private fun parsePrNode(obj: JsonObject, host: String, owner: String, repo: String): GitHubPullSummary {
        val isDraft = obj["isDraft"]?.jsonPrimitive?.booleanOrNull == true
        val state = obj["state"]?.jsonPrimitive?.contentOrNull ?: "OPEN"
        val rollupState = obj["commits"]?.jsonObject?.get("nodes")?.jsonArray?.firstOrNull()
            ?.jsonObject?.get("commit")?.jsonObject?.get("statusCheckRollup")?.jsonObject
            ?.get("state")?.jsonPrimitive?.contentOrNull
        val review = obj["reviewDecision"]?.jsonPrimitive?.contentOrNull
        val tone = when {
            state == "MERGED" -> Home.PullRequest.Tone.MERGED
            isDraft -> Home.PullRequest.Tone.OTHER
            rollupState in setOf("FAILURE", "ERROR") || review == "CHANGES_REQUESTED" -> Home.PullRequest.Tone.ATTENTION
            rollupState in setOf("PENDING", "EXPECTED") -> Home.PullRequest.Tone.WAITING
            review == "APPROVED" && rollupState == "SUCCESS" -> Home.PullRequest.Tone.READY
            else -> Home.PullRequest.Tone.WAITING
        }
        return GitHubPullSummary(
            host = host,
            owner = owner,
            repo = repo,
            number = obj["number"]?.jsonPrimitive?.longOrNull ?: 0L,
            title = obj["title"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            url = obj["url"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            author = obj["author"]?.jsonObject?.get("login")?.jsonPrimitive?.contentOrNull.orEmpty(),
            branch = obj["headRefName"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            draft = isDraft,
            state = state,
            tone = tone,
            additions = obj["additions"]?.jsonPrimitive?.intOrNull ?: 0,
            deletions = obj["deletions"]?.jsonPrimitive?.intOrNull ?: 0,
            commentsCount = obj["comments"]?.jsonObject?.get("totalCount")?.jsonPrimitive?.intOrNull ?: 0,
            updatedAt = obj["updatedAt"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            createdAt = obj["createdAt"]?.jsonPrimitive?.contentOrNull.orEmpty(),
        )
    }

    companion object {
        /** Sample PRs for Demo Mode so users can inspect PRs before signing in. */
        val demoLists: PullRequestLists = PullRequestLists(
            reviewRequested = listOf(
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "forecast",
                    number = 415,
                    title = "Add Material You dynamic widget colors",
                    url = "https://github.com/sheprd-labs/forecast/pull/415",
                    author = "maya",
                    branch = "feat/material-you-widget",
                    tone = Home.PullRequest.Tone.READY,
                    additions = 184,
                    deletions = 29,
                    commentsCount = 4,
                    updatedAt = "2026-11-29T13:20:00Z",
                ),
            ),
            mine = listOf(
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "forecast",
                    number = 412,
                    title = "Fix Glance widget background refresh",
                    url = "https://github.com/sheprd-labs/forecast/pull/412",
                    author = "you",
                    branch = "fix/widget-refresh",
                    tone = Home.PullRequest.Tone.WAITING,
                    additions = 92,
                    deletions = 14,
                    commentsCount = 2,
                    updatedAt = "2026-11-29T14:15:00Z",
                ),
                GitHubPullSummary(
                    owner = "sheprd-labs",
                    repo = "website",
                    number = 88,
                    title = "Tighten hero copy for Android launch",
                    url = "https://github.com/sheprd-labs/website/pull/88",
                    author = "you",
                    branch = "copy/android-launch",
                    draft = true,
                    tone = Home.PullRequest.Tone.OTHER,
                    additions = 31,
                    deletions = 47,
                    commentsCount = 0,
                    updatedAt = "2026-11-28T19:00:00Z",
                ),
            ),
        )
    }
}
