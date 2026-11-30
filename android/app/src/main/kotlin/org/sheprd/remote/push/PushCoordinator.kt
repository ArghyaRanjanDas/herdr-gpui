package org.sheprd.remote.push

import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import org.sheprd.model.Computer
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.PushApiPayloads
import org.sheprd.model.PushRelayCredential
import org.sheprd.model.PushRelayEnvironment
import org.sheprd.model.PushRelayKind
import org.sheprd.model.PushRelayPlatform
import org.sheprd.model.SeenAlerts
import org.sheprd.model.SelfTestPush
import org.sheprd.model.SheprdJson
import org.sheprd.remote.BuildConfig
import org.sheprd.remote.net.RemoteClient
import java.io.File
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

data class PushTestStatus(
    val id: String,
    val source: String,
    val sentAtMs: Long,
    val arrivedAtMs: Long? = null,
    val error: String? = null,
) {
    val latencyMs: Long? get() = arrivedAtMs?.let { (it - sentAtMs).coerceAtLeast(0L) }
}

data class PushUiState(
    val environment: PushRelayEnvironment = defaultEnvironment(),
    val fcmTokenAvailable: Boolean = false,
    val attested: Boolean = false,
    val credentialExpiresS: Long? = null,
    val perComputerDelivery: Map<String, String> = emptyMap(),
    val lastError: String? = null,
    val testStatus: PushTestStatus? = null,
) {
    companion object {
        fun defaultEnvironment(): PushRelayEnvironment =
            if (BuildConfig.DEBUG) PushRelayEnvironment.SANDBOX else PushRelayEnvironment.PRODUCTION
    }
}

/**
 * Coordinates Android sealed push notifications end-to-end:
 * - Persists the FCM registration token & attested [PushRelayCredential]
 * - Reuses each computer's current handle while the FCM token and credential are unchanged
 * - Retains replaced handles in a bounded pending-revocation queue and revokes them with bounded retries
 * - Registers handles with paired computers via `POST /api/apns`
 * - Clears computers via `pushRelayOff` and revokes every retained handle on opt-out/unpair
 * - Drives computer test pushes (`POST /api/apns/test`) and phone self-tests (`POST /v1/push`)
 */
class PushCoordinator(
    private val context: Context,
) {
    val notifyKeys = NotifyKeyStore(context)
    val relayClient = PushRelayClient()
    val seenAlerts = SeenAlerts()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val attestMutex = Mutex()
    private val revokeMutex = Mutex()
    private val deviceMutexes = ConcurrentHashMap<String, Mutex>()
    private val stateFile = File(context.filesDir, "push_relay_state.json")

    private fun deviceMutex(deviceId: String): Mutex =
        deviceMutexes.computeIfAbsent(deviceId) { Mutex() }

    @Serializable
    private data class ActiveHandle(
        val handle: String,
        val fcmToken: String,
        val credential: String,
        val environment: PushRelayEnvironment,
    )

    @Serializable
    private data class PersistedState(
        val fcmToken: String? = null,
        val credential: PushRelayCredential? = null,
        val activeHandles: Map<String, ActiveHandle> = emptyMap(),
        val pendingRevocations: List<String> = emptyList(),
    )

    private var persisted: PersistedState = loadPersisted()

    private val _ui = MutableStateFlow(
        PushUiState(
            environment = PushUiState.defaultEnvironment(),
            fcmTokenAvailable = !persisted.fcmToken.isNullOrBlank(),
            attested = persisted.credential?.isValid(nowS()) == true,
            credentialExpiresS = persisted.credential?.expiresS,
        ),
    )
    val ui: StateFlow<PushUiState> = _ui.asStateFlow()

    /** Called by [SheprdFirebaseMessagingService.onNewToken] or startup FCM token fetch. */
    fun onFcmToken(token: String) {
        val clean = token.trim()
        if (clean.length < 16) return
        synchronized(this) {
            if (persisted.fcmToken == clean) return
            persisted = persisted.copy(fcmToken = clean)
            savePersisted(persisted)
        }
        _ui.update { it.copy(fcmTokenAvailable = true, lastError = null) }
    }

    /** Attempts to fetch the current FCM registration token if Firebase is configured in this build. */
    fun refreshFcmTokenIfAvailable(onToken: (String) -> Unit = {}) {
        runCatching {
            com.google.firebase.messaging.FirebaseMessaging.getInstance().token
                .addOnSuccessListener { token ->
                    if (!token.isNullOrBlank()) {
                        onFcmToken(token)
                        onToken(token)
                    }
                }
        }
        scope.launch { drainPendingRevocations() }
    }

    /**
     * Registers this phone's sealed FCM alert handle and per-computer `notify_key` on [computer]
     * via `POST /api/apns`. Serialized per computer across handle lookup, server registration,
     * and local state update so concurrent callers (startup token refresh, live socket open,
     * opt-out) cannot register out-of-order and revoke the computer's active handle.
     */
    suspend fun syncComputerRegistration(
        computer: Computer,
        client: RemoteClient,
        bearer: String,
        isPushRelayEnabled: () -> Boolean,
        liveStyle: () -> LiveActivityStyle,
    ) {
        var shouldDrainRevocations = false
        deviceMutex(computer.device).withLock {
            if (!isPushRelayEnabled()) {
                runCatching {
                    client.registerPush(PushApiPayloads.pushRelayOffJson(), bearer)
                }
                shouldDrainRevocations = queueDeviceHandleRevocation(computer.device)
                _ui.update { it.copy(perComputerDelivery = it.perComputerDelivery + (computer.device to "off")) }
                return@withLock
            }

            val token = currentToken() ?: run {
                _ui.update { it.copy(perComputerDelivery = it.perComputerDelivery + (computer.device to "waiting_fcm")) }
                return@withLock
            }

            val credential = ensureCredential() ?: return@withLock
            val notifyKey = runCatching {
                notifyKeys.publicKeyBase64Url(computer.device)
            }.getOrElse { err ->
                _ui.update { it.copy(lastError = err.message ?: "Notification key store error") }
                return@withLock
            }

            val existing = synchronized(this) { persisted.activeHandles[computer.device] }
            val reuseExisting = existing != null &&
                existing.fcmToken == token &&
                existing.credential == credential.credential &&
                existing.environment == credential.environment

            val handle = if (reuseExisting) {
                existing!!.handle
            } else {
                runCatching {
                    credential.handle(
                        token = token,
                        kind = PushRelayKind.ALERT,
                        platform = PushRelayPlatform.FCM,
                    )
                }.getOrElse { err ->
                    _ui.update { it.copy(lastError = err.message) }
                    return@withLock
                }
            }

            val body = PushApiPayloads.registerJson(
                alertHandle = handle,
                environment = credential.environment,
                notifyKeyBase64Url = notifyKey,
                genericDetail = liveStyle() == LiveActivityStyle.PRIVATE,
            )
            runCatching {
                val answer = client.registerPush(body, bearer)
                var replacedHandle: String? = null
                synchronized(this) {
                    val previous = persisted.activeHandles[computer.device]
                    if (previous != null && previous.handle != handle) {
                        replacedHandle = previous.handle
                    }
                    val updatedPending = if (replacedHandle != null) {
                        (persisted.pendingRevocations + replacedHandle!!).distinct().takeLast(MAX_PENDING_REVOCATIONS)
                    } else {
                        persisted.pendingRevocations
                    }
                    persisted = persisted.copy(
                        activeHandles = persisted.activeHandles + (
                            computer.device to ActiveHandle(
                                handle = handle,
                                fcmToken = token,
                                credential = credential.credential,
                                environment = credential.environment,
                            )
                        ),
                        pendingRevocations = updatedPending,
                    )
                    savePersisted(persisted)
                }
                shouldDrainRevocations = replacedHandle != null
                _ui.update {
                    it.copy(
                        perComputerDelivery = it.perComputerDelivery + (computer.device to (answer.delivery ?: "off")),
                        lastError = null,
                    )
                }
            }.onFailure { err ->
                _ui.update { it.copy(lastError = "Registering push on ${computer.name} failed: ${err.message}") }
            }
        }
        if (shouldDrainRevocations) {
            scope.launch { drainPendingRevocations() }
        }
    }

    /** Disables Push Relay everywhere: clears every online computer and revokes every retained handle. */
    suspend fun disablePushRelay(onlineComputers: List<Triple<Computer, RemoteClient, String>>) {
        val onlineByDevice = onlineComputers.associateBy { it.first.device }
        val allDevices = (onlineByDevice.keys + synchronized(this) { persisted.activeHandles.keys }).toList()
        for (deviceId in allDevices) {
            deviceMutex(deviceId).withLock {
                onlineByDevice[deviceId]?.let { (_, client, bearer) ->
                    runCatching { client.registerPush(PushApiPayloads.pushRelayOffJson(), bearer) }
                    _ui.update { it.copy(perComputerDelivery = it.perComputerDelivery + (deviceId to "off")) }
                }
                queueDeviceHandleRevocation(deviceId)
            }
        }
        drainPendingRevocations()
    }

    /** Cleans up notify key and revokes handle when a computer is unpaired. */
    fun onComputerRemoved(deviceId: String) {
        notifyKeys.removeComputer(deviceId)
        scope.launch { revokeDeviceHandles(deviceId) }
        _ui.update { it.copy(perComputerDelivery = it.perComputerDelivery - deviceId) }
    }

    /** Sends a real sealed test push from a paired computer via `POST /api/apns/test`. */
    suspend fun sendComputerTestPush(
        computer: Computer,
        client: RemoteClient,
        bearer: String,
    ) {
        val testId = UUID.randomUUID().toString().uppercase()
        val nowMs = System.currentTimeMillis()
        _ui.update {
            it.copy(
                testStatus = PushTestStatus(
                    id = testId,
                    source = computer.name,
                    sentAtMs = nowMs,
                ),
            )
        }
        runCatching {
            val answer = client.sendTestPush(testId, bearer)
            if (answer.outcome != "delivered") {
                val msg = when (answer.outcome) {
                    "gone" -> "Push token expired on ${computer.name}. Reopen Sheprd to refresh."
                    "limited" -> "Rate limited on push relay. Try again in a minute."
                    "unreachable" -> "${computer.name} could not reach the push relay."
                    "refused" -> "Push relay refused the handle (HTTP ${answer.status ?: 403})."
                    else -> "${computer.name} answered: ${answer.outcome}"
                }
                _ui.update { it.copy(testStatus = it.testStatus?.copy(error = msg)) }
            }
        }.onFailure { err ->
            _ui.update {
                it.copy(testStatus = it.testStatus?.copy(error = err.message ?: "Test push request failed"))
            }
        }
    }

    /** Sends a self-test push straight through `POST /v1/push` using the phone's own notify key. */
    suspend fun sendSelfTestPush() {
        val token = currentToken()
        if (token == null) {
            _ui.update {
                it.copy(
                    testStatus = PushTestStatus(
                        id = "",
                        source = "This phone",
                        sentAtMs = System.currentTimeMillis(),
                        error = "No FCM registration token yet. Ensure Google Play Services and google-services.json are configured.",
                    ),
                )
            }
            return
        }
        val credential = ensureCredential() ?: return
        val ownKey = runCatching { notifyKeys.ownKeyPair() }.getOrElse { err ->
            _ui.update {
                it.copy(
                    testStatus = PushTestStatus(
                        id = "",
                        source = "This phone",
                        sentAtMs = System.currentTimeMillis(),
                        error = err.message ?: "Notification key store error",
                    ),
                )
            }
            return
        }
        val testId = UUID.randomUUID().toString().uppercase()
        val nowMs = System.currentTimeMillis()
        _ui.update {
            it.copy(
                testStatus = PushTestStatus(
                    id = testId,
                    source = "This phone",
                    sentAtMs = nowMs,
                ),
            )
        }
        val handle = credential.handle(
            token = token,
            kind = PushRelayKind.ALERT,
            platform = PushRelayPlatform.FCM,
        )
        val req = SelfTestPush.request(
            id = testId,
            handle = handle,
            devicePublicSec1 = ownKey.publicSec1,
        )
        val outcome = relayClient.push(credential.environment, req)
        if (outcome.needsNewCredential) {
            clearCredential()
        }
        outcome.failureMessage?.let { failure ->
            _ui.update { it.copy(testStatus = it.testStatus?.copy(error = failure)) }
        }
    }

    /** Called by [PushMessageHandler] when a decrypted test alert arrives on this device. */
    fun recordTestReceipt(testId: String) {
        val nowMs = System.currentTimeMillis()
        _ui.update { current ->
            val st = current.testStatus
            if (st != null && st.id.equals(testId, ignoreCase = true)) {
                current.copy(testStatus = st.copy(arrivedAtMs = nowMs, error = null))
            } else {
                current
            }
        }
    }

    private suspend fun ensureCredential(): PushRelayCredential? = attestMutex.withLock {
        val env = PushUiState.defaultEnvironment()
        val existing = synchronized(this) { persisted.credential }
        val now = nowS()
        if (existing != null && existing.environment == env && existing.isValid(now) && !existing.needsRenewal(now)) {
            return existing
        }
        return runCatching {
            val fresh = relayClient.attest(env)
            synchronized(this) {
                persisted = persisted.copy(credential = fresh)
                savePersisted(persisted)
            }
            _ui.update {
                it.copy(
                    attested = true,
                    credentialExpiresS = fresh.expiresS,
                    lastError = null,
                )
            }
            fresh
        }.getOrElse { err ->
            if (existing != null && existing.environment == env && existing.isValid(now)) {
                existing
            } else {
                _ui.update { it.copy(attested = false, lastError = err.message) }
                null
            }
        }
    }

    private suspend fun revokeDeviceHandles(deviceId: String) {
        val queued = deviceMutex(deviceId).withLock {
            queueDeviceHandleRevocation(deviceId)
        }
        if (queued || synchronized(this) { persisted.pendingRevocations.isNotEmpty() }) {
            drainPendingRevocations()
        }
    }

    private fun queueDeviceHandleRevocation(deviceId: String): Boolean = synchronized(this) {
        val active = persisted.activeHandles[deviceId]?.handle
        val updatedPending = if (active != null) {
            (persisted.pendingRevocations + active).distinct().takeLast(MAX_PENDING_REVOCATIONS)
        } else {
            persisted.pendingRevocations
        }
        persisted = persisted.copy(
            activeHandles = persisted.activeHandles - deviceId,
            pendingRevocations = updatedPending,
        )
        savePersisted(persisted)
        active != null
    }

    /** Revokes all queued handles with bounded retries; keeps any unreachable ones for a later attempt. */
    private suspend fun drainPendingRevocations() = revokeMutex.withLock {
        val snapshot = synchronized(this) { persisted.pendingRevocations }
        if (snapshot.isEmpty()) return@withLock
        val env = PushUiState.defaultEnvironment()
        val revoked = HashSet<String>()
        for (handle in snapshot) {
            var ok = false
            for (delayMs in REVOKE_RETRY_DELAYS_MS) {
                if (delayMs > 0L) delay(delayMs)
                if (relayClient.revoke(env, handle)) {
                    ok = true
                    break
                }
            }
            if (ok) revoked.add(handle)
        }
        if (revoked.isNotEmpty()) {
            synchronized(this) {
                persisted = persisted.copy(
                    pendingRevocations = persisted.pendingRevocations.filterNot { it in revoked },
                )
                savePersisted(persisted)
            }
        }
    }

    private fun clearCredential() {
        synchronized(this) {
            persisted = persisted.copy(credential = null)
            savePersisted(persisted)
        }
        _ui.update { it.copy(attested = false, credentialExpiresS = null) }
    }

    private fun currentToken(): String? = synchronized(this) { persisted.fcmToken }

    private fun nowS(): Long = System.currentTimeMillis() / 1000L

    private fun loadPersisted(): PersistedState = runCatching {
        if (!stateFile.exists()) PersistedState()
        else SheprdJson.decodeFromString(PersistedState.serializer(), stateFile.readText())
    }.getOrDefault(PersistedState())

    private fun savePersisted(state: PersistedState) {
        runCatching {
            val encoded = SheprdJson.encodeToString(PersistedState.serializer(), state)
            val tmp = File(stateFile.parentFile, "${stateFile.name}.tmp")
            tmp.writeText(encoded)
            if (!tmp.renameTo(stateFile)) {
                stateFile.writeText(encoded)
                tmp.delete()
            }
        }
    }

    companion object {
        private const val MAX_PENDING_REVOCATIONS = 64
        private val REVOKE_RETRY_DELAYS_MS = longArrayOf(0L, 400L, 1200L)
    }
}
