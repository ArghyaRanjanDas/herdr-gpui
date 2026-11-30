package org.sheprd.remote.net

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.sheprd.github.LeaseAnswer
import org.sheprd.model.ApiModels
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatSnapshot
import org.sheprd.model.CheckLogExcerpt
import org.sheprd.model.ComputerUpdate
import org.sheprd.model.Created
import org.sheprd.model.FileDiff
import org.sheprd.model.Fingerprint
import org.sheprd.model.Home
import org.sheprd.model.NewChatRequest
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewSources
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.PushApiPayloads
import org.sheprd.model.SearchAnswer
import org.sheprd.model.SessionMessage
import org.sheprd.model.SheprdJson
import org.sheprd.model.TermAction
import org.sheprd.model.TermPrompt
import org.sheprd.model.TextShortcuts
import java.io.File
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

class RemoteStatusException(val statusCode: Int, message: String) : Exception(message)
class UnauthorizedDeviceException : Exception("This device was unpaired or revoked on the computer")

/**
 * Typed HTTPS + WebSocket client for `sheprd-remote-control` at one origin,
 * trusting only the computer's pinned CA (`PinnedTrustManager`).
 */
class RemoteClient(
    val origin: String,
    val fingerprint: Fingerprint,
) {
    private val isLoopback = origin.startsWith("https://127.0.0.1:")
    private val client: OkHttpClient = PinnedTrustManager.buildClient(fingerprint, isLoopbackRelay = isLoopback)

    suspend fun pingFingerprint(): String {
        @Serializable data class Ping(val fingerprint: String)
        return send<Ping>("GET", "/api/ping", timeoutSec = 3).fingerprint
    }

    suspend fun claim(req: ApiModels.ClaimRequest): ApiModels.ClaimResponse =
        send("POST", "/api/pair/claim", bodyJson = SheprdJson.encodeToString(ApiModels.ClaimRequest.serializer(), req))

    suspend fun claimStatus(claimId: String): ApiModels.ClaimStatusResponse =
        send("GET", "/api/pair/claim/${seg(claimId)}")

    suspend fun startSession(device: String, key: DeviceKey): ApiModels.SessionResponse {
        val challenge = try {
            send<ApiModels.ChallengeResponse>(
                "POST",
                "/api/session/challenge",
                bodyJson = SheprdJson.encodeToString(ApiModels.ChallengeRequest.serializer(), ApiModels.ChallengeRequest(device)),
            )
        } catch (e: RemoteStatusException) {
            if (e.statusCode == 403) throw UnauthorizedDeviceException()
            throw e
        }
        val toSign = SessionMessage.bytes(challenge.nonce)
        val sig = key.signBase64Url(toSign)
        return send(
            "POST",
            "/api/session",
            bodyJson = SheprdJson.encodeToString(
                ApiModels.SessionRequest.serializer(),
                ApiModels.SessionRequest(challenge.challenge, sig),
            ),
        )
    }

    fun openLiveSocket(bearer: String, listener: WebSocketListener): WebSocket {
        val wsUrl = origin.replaceFirst("https://", "wss://") + "/api/v2/live"
        val wsClient = client.newBuilder().readTimeout(0, TimeUnit.SECONDS).build()
        val req = Request.Builder()
            .url(wsUrl)
            .header("Authorization", "Bearer $bearer")
            .build()
        return wsClient.newWebSocket(req, listener)
    }

    suspend fun getHome(bearer: String): Home = send("GET", "/api/v2/home", bearer = bearer)

    suspend fun getChat(pane: String, bearer: String): ChatSnapshot =
        send("GET", "/api/v2/chat/${seg(pane)}", bearer = bearer)

    suspend fun sendCommand(command: ChatCommand, pane: String, bearer: String): String? {
        @Serializable data class Answer(val rejected: String? = null)
        return send<Answer>(
            "POST",
            "/api/chat/${seg(pane)}/command",
            bodyJson = command.toJsonObject().toString(),
            bearer = bearer,
        ).rejected
    }

    suspend fun uploadChatImage(bytes: ByteArray, pane: String, bearer: String): String {
        @Serializable data class Answer(val id: String)
        return sendBinary<Answer>("POST", "/api/chat/${seg(pane)}/upload", bytes, bearer, timeoutSec = 60).id
    }

    suspend fun downloadSharedFile(fileId: String, destFile: File, bearer: String): File =
        withContext(Dispatchers.IO) {
            val req = Request.Builder()
                .url("$origin/api/v2/files/${seg(fileId)}")
                .header("Authorization", "Bearer $bearer")
                .build()
            client.newBuilder().readTimeout(60, TimeUnit.SECONDS).build().newCall(req).execute().use { res ->
                if (!res.isSuccessful) throw RemoteStatusException(res.code, "Could not download file (HTTP ${res.code})")
                res.body?.byteStream()?.use { input ->
                    destFile.outputStream().use { output -> input.copyTo(output) }
                } ?: error("Empty response body")
                destFile
            }
        }

    suspend fun newOptions(bearer: String): NewOptions = send("GET", "/api/v2/new", bearer = bearer)

    suspend fun newSources(cwd: String, bearer: String): NewSources? = try {
        send("GET", "/api/v2/new/sources?cwd=${q(cwd)}", bearer = bearer, timeoutSec = 30)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun createProject(req: NewProjectRequest, bearer: String): String {
        @Serializable data class Answer(val path: String)
        return send<Answer>(
            "POST",
            "/api/v2/projects",
            bodyJson = SheprdJson.encodeToString(NewProjectRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = 260,
        ).path
    }

    suspend fun createWorkspace(req: NewWorkspaceRequest, bearer: String): Created =
        send(
            "POST",
            "/api/v2/workspaces",
            bodyJson = SheprdJson.encodeToString(NewWorkspaceRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = if (req.source?.kind == "pull") 100 else 30,
        )

    suspend fun startChat(req: NewChatRequest, workspace: String, bearer: String): Created =
        send(
            "POST",
            "/api/v2/workspaces/${seg(workspace)}/chats",
            bodyJson = SheprdJson.encodeToString(NewChatRequest.serializer(), req),
            bearer = bearer,
            timeoutSec = 30,
        )

    suspend fun newTerminal(workspace: String, bearer: String): String {
        @Serializable data class Answer(val pane: String)
        return send<Answer>("POST", "/api/v2/workspaces/${seg(workspace)}/terminals", bodyJson = "{}", bearer = bearer, timeoutSec = 30).pane
    }

    suspend fun termKeys(keys: List<String>, pane: String, bearer: String) {
        @Serializable data class Body(val keys: List<String>)
        sendUnit("POST", "/api/term/${seg(pane)}/keys", SheprdJson.encodeToString(Body.serializer(), Body(keys)), bearer)
    }

    suspend fun termPaste(text: String, pane: String, bearer: String) {
        @Serializable data class Body(val text: String)
        sendUnit("POST", "/api/term/${seg(pane)}/paste", SheprdJson.encodeToString(Body.serializer(), Body(text)), bearer)
    }

    suspend fun termPrompt(pane: String, bearer: String): TermPrompt? =
        send<TermPrompt.Answer>("GET", "/api/term/${seg(pane)}/prompt", bearer = bearer).prompt

    suspend fun termChoose(choice: TermPrompt.Choice, prompt: TermPrompt, text: String?, pane: String, bearer: String) {
        @Serializable data class Body(val question: List<String>, val number: Int, val label: String, val text: String? = null)
        sendUnit(
            "POST",
            "/api/term/${seg(pane)}/prompt",
            SheprdJson.encodeToString(Body.serializer(), Body(prompt.question, choice.number, choice.label, text)),
            bearer,
        )
    }

    suspend fun termUploadImage(bytes: ByteArray, pane: String, bearer: String) {
        sendBinaryUnit("POST", "/api/term/${seg(pane)}/upload", bytes, bearer, timeoutSec = 60)
    }

    suspend fun termUploadFile(bytes: ByteArray, name: String, pane: String, bearer: String) {
        sendBinaryUnit("POST", "/api/term/${seg(pane)}/file?name=${q(name)}", bytes, bearer, timeoutSec = 300)
    }

    suspend fun termAction(action: TermAction, pane: String, bearer: String): String? {
        @Serializable data class Body(val action: String)
        @Serializable data class Answer(val pane: String? = null)
        return send<Answer>(
            "POST",
            "/api/term/${seg(pane)}/action",
            bodyJson = SheprdJson.encodeToString(Body.serializer(), Body(action.wire)),
            bearer = bearer,
        ).pane
    }

    suspend fun convertToChat(offer: Home.TerminalRow.ConvertOffer, bearer: String): String? {
        @Serializable data class Body(val agent: String)
        @Serializable data class Answer(val pane: String? = null)
        return send<Answer>(
            "POST",
            "/api/v2/term/${seg(offer.pane)}/convert",
            bodyJson = SheprdJson.encodeToString(Body.serializer(), Body(offer.agent)),
            bearer = bearer,
            timeoutSec = 90,
        ).pane
    }

    suspend fun renamePane(label: String, pane: String, bearer: String) {
        val body = buildJsonObject { put("label", label) }.toString()
        sendUnit("POST", "/api/term/${seg(pane)}/rename", body, bearer)
    }

    suspend fun renameWorkspace(workspace: String, label: String, bearer: String) {
        val body = buildJsonObject { put("label", label) }.toString()
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/rename", body, bearer)
    }

    suspend fun closeWorkspace(workspace: String, bearer: String) {
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/close", "{}", bearer, timeoutSec = 40)
    }

    suspend fun removeWorktree(workspace: String, discard: Boolean, bearer: String) {
        val suffix = if (discard) "?discard=true" else ""
        sendUnit("POST", "/api/v2/workspaces/${seg(workspace)}/remove-worktree$suffix", "{}", bearer, timeoutSec = 80)
    }

    suspend fun changes(workspace: String, scope: ChangeScope, bearer: String): ChangeList =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/changes?scope=${scope.wire}", bearer = bearer, timeoutSec = 30)

    suspend fun fileDiff(path: String, workspace: String, scope: ChangeScope, bearer: String): FileDiff =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/changes/diff?path=${q(path)}&scope=${scope.wire}", bearer = bearer, timeoutSec = 30)

    suspend fun checks(workspace: String, bearer: String): PullRequestChecks =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/checks", bearer = bearer, timeoutSec = 30)

    suspend fun checkLog(job: Long, workspace: String, bearer: String): CheckLogExcerpt =
        send("GET", "/api/v2/workspaces/${seg(workspace)}/checks/$job/log", bearer = bearer, timeoutSec = 30)

    suspend fun githubTokenLease(host: String, bearer: String): LeaseAnswer =
        send("GET", "/api/v2/github/token?host=${q(host)}", bearer = bearer, timeoutSec = 30)

    suspend fun summarize(pane: String, bearer: String) {
        sendUnit("POST", "/api/v2/chat/${seg(pane)}/summarize", "{}", bearer)
    }

    suspend fun suggestTitle(pane: String, bearer: String): String {
        @Serializable data class Answer(val title: String)
        return send<Answer>("POST", "/api/v2/chat/${seg(pane)}/title", bodyJson = "{}", bearer = bearer, timeoutSec = 100).title
    }

    suspend fun setFavorite(favorite: Boolean, pane: String, bearer: String) {
        val body = buildJsonObject { put("pane", pane); put("favorite", favorite) }.toString()
        sendUnit("POST", "/api/v2/favorites", body, bearer)
    }

    suspend fun setRead(read: Boolean, panes: List<String>, bearer: String) {
        @Serializable data class Body(val panes: List<String>, val read: Boolean)
        sendUnit("POST", "/api/v2/read", SheprdJson.encodeToString(Body.serializer(), Body(panes, read)), bearer)
    }

    suspend fun offerTags(tags: Home.Tags, bearer: String): Home.Tags =
        send("PUT", "/api/v2/tags", bodyJson = SheprdJson.encodeToString(Home.Tags.serializer(), tags), bearer = bearer)

    suspend fun getShortcuts(bearer: String): TextShortcuts = send("GET", "/api/v2/shortcuts", bearer = bearer)

    suspend fun offerShortcuts(shortcuts: TextShortcuts, bearer: String): TextShortcuts =
        send("PUT", "/api/v2/shortcuts", bodyJson = SheprdJson.encodeToString(TextShortcuts.serializer(), shortcuts), bearer = bearer)

    suspend fun relayInfo(bearer: String): ApiModels.RelayInfo? = try {
        send("GET", "/api/relay", bearer = bearer)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun enrollRelay(keys: ApiModels.RelayKeys, bearer: String) {
        sendUnit("POST", "/api/relay", SheprdJson.encodeToString(ApiModels.RelayKeys.serializer(), keys), bearer)
    }

    suspend fun search(query: String, bearer: String): SearchAnswer? = try {
        send("GET", "/api/v2/search?q=${q(query)}", bearer = bearer)
    } catch (e: RemoteStatusException) {
        if (e.statusCode == 404) null else throw e
    }

    suspend fun computerUpdate(bearer: String): ComputerUpdate = send("GET", "/api/v2/update", bearer = bearer)
    suspend fun askToUpdate(bearer: String): ComputerUpdate = send("POST", "/api/v2/update", bodyJson = "{}", bearer = bearer)

    suspend fun registerWebPush(sub: ApiModels.WebPushSubscription, bearer: String) {
        sendUnit("POST", "/api/push", SheprdJson.encodeToString(ApiModels.WebPushSubscription.serializer(), sub), bearer)
    }

    /** Registers or clears this device's sealed push relay handle & notify key (`POST /api/apns`). */
    suspend fun registerPush(bodyJson: String, bearer: String): PushApiPayloads.RegisterAnswer =
        send("POST", "/api/apns", bodyJson = bodyJson, bearer = bearer)

    /** Asks this computer to send one sealed test alert via the push relay (`POST /api/apns/test`). */
    suspend fun sendTestPush(testId: String, bearer: String): PushApiPayloads.TestAnswer =
        send("POST", "/api/apns/test", bodyJson = PushApiPayloads.testPushRequestJson(testId), bearer = bearer)

    private suspend inline fun <reified T> send(
        method: String,
        path: String,
        bodyJson: String? = null,
        bearer: String? = null,
        timeoutSec: Long = 15,
    ): T = withContext(Dispatchers.IO) {
        val text = executeRaw(method, path, bodyJson, bearer, timeoutSec)
        SheprdJson.decodeFromString<T>(text)
    }

    private suspend fun sendUnit(
        method: String,
        path: String,
        bodyJson: String? = null,
        bearer: String? = null,
        timeoutSec: Long = 15,
    ) = withContext(Dispatchers.IO) {
        executeRaw(method, path, bodyJson, bearer, timeoutSec)
        Unit
    }

    private suspend inline fun <reified T> sendBinary(
        method: String,
        path: String,
        bytes: ByteArray,
        bearer: String,
        timeoutSec: Long,
    ): T = withContext(Dispatchers.IO) {
        val req = Request.Builder()
            .url(origin + path)
            .header("Authorization", "Bearer $bearer")
            .method(method, bytes.toRequestBody("application/octet-stream".toMediaType()))
            .build()
        val callClient = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS).build()
        callClient.newCall(req).execute().use { res ->
            val body = res.body?.string().orEmpty()
            if (!res.isSuccessful) throw RemoteStatusException(res.code, extractRefusal(res.code, body))
            SheprdJson.decodeFromString<T>(body)
        }
    }

    private suspend fun sendBinaryUnit(method: String, path: String, bytes: ByteArray, bearer: String, timeoutSec: Long) =
        withContext(Dispatchers.IO) {
            val req = Request.Builder()
                .url(origin + path)
                .header("Authorization", "Bearer $bearer")
                .method(method, bytes.toRequestBody("application/octet-stream".toMediaType()))
                .build()
            val callClient = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS).build()
            callClient.newCall(req).execute().use { res ->
                val body = res.body?.string().orEmpty()
                if (!res.isSuccessful) throw RemoteStatusException(res.code, extractRefusal(res.code, body))
            }
        }

    private fun executeRaw(
        method: String,
        path: String,
        bodyJson: String?,
        bearer: String?,
        timeoutSec: Long,
    ): String {
        val url = (origin + path).toHttpUrlOrNull() ?: throw IllegalArgumentException("Invalid URL: $origin$path")
        val builder = Request.Builder().url(url)
        if (bearer != null) builder.header("Authorization", "Bearer $bearer")
        when (method) {
            "GET", "DELETE" -> builder.method(method, null)
            else -> builder.method(method, (bodyJson ?: "{}").toRequestBody("application/json".toMediaType()))
        }
        val callClient = client.newBuilder().readTimeout(timeoutSec, TimeUnit.SECONDS).build()
        callClient.newCall(builder.build()).execute().use { res ->
            val text = res.body?.string().orEmpty()
            if (!res.isSuccessful) throw RemoteStatusException(res.code, extractRefusal(res.code, text))
            return text
        }
    }

    private fun extractRefusal(code: Int, body: String): String {
        return try {
            val el: JsonElement = SheprdJson.parseToJsonElement(body)
            val obj = el as? kotlinx.serialization.json.JsonObject
            obj?.get("error")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
                ?: obj?.get("message")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
                ?: "Computer refused request (HTTP $code)"
        } catch (_: Exception) {
            body.trim().take(200).ifEmpty { "Computer refused request (HTTP $code)" }
        }
    }

    private fun seg(text: String): String = URLEncoder.encode(text, "UTF-8").replace("+", "%20")
    private fun q(text: String): String = URLEncoder.encode(text, "UTF-8").replace("+", "%20")
}
