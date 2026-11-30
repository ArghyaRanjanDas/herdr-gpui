package org.sheprd.relay

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.Serializable
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.sheprd.model.Base64Url
import org.sheprd.model.SheprdJson
import org.sheprd.tunnel.Tunnel
import java.io.Closeable
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.TimeUnit

/**
 * Local loopback proxy (`https://127.0.0.1:<ephemeralPort>`) that tunnels each TCP connection
 * through a Sheprd WebSocket relay inside an end-to-end `Noise_IKpsk2` + `ML-KEM-768` tunnel.
 *
 * OkHttp connects to `https://127.0.0.1:<port>` with the computer's pinned CA TrustManager,
 * giving full TLS authentication + post-quantum E2E relay transport with zero changes to API callers.
 */
class RelayProxy(
    private val relayEndpoint: String,
    private val routeBytes: ByteArray,
    private val listenerIdentity: Tunnel.Identity,
    private val dialKey: RelayProof.P256KeyPair,
    private val tunnelLocalKey: Tunnel.X25519KeyPair,
    private val httpClient: OkHttpClient = sharedRelayHttpClient,
) : Closeable {
    private val serverSocket = ServerSocket(0, 8, InetAddress.getLoopbackAddress())
    private val scope = CoroutineScope(Dispatchers.IO + Job())

    val port: Int get() = serverSocket.localPort
    val origin: String get() = "https://127.0.0.1:$port"

    init {
        scope.launch { acceptLoop() }
    }

    private fun acceptLoop() {
        while (scope.isActive && !serverSocket.isClosed) {
            val client = try {
                serverSocket.accept()
            } catch (_: Exception) {
                break
            }
            scope.launch { bridgeSocket(client) }
        }
    }

    private suspend fun bridgeSocket(socket: Socket) {
        socket.use { sock ->
            sock.tcpNoDelay = true
            val wsUrl = buildDialUrl(relayEndpoint, routeBytes)
            val proofName = RelayProof.proofName(relayEndpoint)
            val tunnelReady = CompletableDeferred<Pair<WebSocket, Tunnel.Transport>>()
            val frameDecoder = Tunnel.Frame.Decoder()
            var initiator: Tunnel.Initiator? = null
            var activeTransport: Tunnel.Transport? = null

            val listener = object : WebSocketListener() {
                override fun onMessage(webSocket: WebSocket, text: String) {
                    try {
                        val msg = SheprdJson.decodeFromString<RelayControlMessage>(text)
                        when {
                            msg.challenge != null -> {
                                val nonce = Base64Url.decode(msg.challenge)
                                    ?: throw IllegalStateException("Bad relay challenge nonce")
                                val signed = RelayProof.dialSigned(proofName, nonce, routeBytes)
                                webSocket.send(RelayProof.Hello.sign(dialKey, signed).toJsonString())
                            }
                            msg.status == "ready" -> {
                                val (init, first) = Tunnel.Initiator.session(
                                    local = tunnelLocalKey,
                                    listener = listenerIdentity,
                                    route = routeBytes,
                                )
                                initiator = init
                                webSocket.send(Tunnel.Frame.encode(first).toByteString())
                            }
                            msg.error != null -> {
                                tunnelReady.completeExceptionally(IllegalStateException("Relay refused: ${msg.error}"))
                                webSocket.close(1000, "refused")
                            }
                        }
                    } catch (e: Exception) {
                        tunnelReady.completeExceptionally(e)
                        webSocket.close(1011, "protocol error")
                    }
                }

                override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                    try {
                        frameDecoder.push(bytes.toByteArray())
                        while (true) {
                            val frame = frameDecoder.next() ?: break
                            val transport = activeTransport
                            if (transport == null) {
                                val init = initiator ?: throw IllegalStateException("Unexpected frame before ready")
                                val (t, _) = init.finish(frame)
                                activeTransport = t
                                tunnelReady.complete(webSocket to t)
                            } else {
                                when (val opened = transport.open(frame)) {
                                    is Tunnel.Transport.Opened.Data -> {
                                        sock.getOutputStream().write(opened.bytes)
                                        sock.getOutputStream().flush()
                                    }
                                    Tunnel.Transport.Opened.Closed -> {
                                        webSocket.close(1000, "closed")
                                        sock.close()
                                    }
                                }
                            }
                        }
                    } catch (e: Exception) {
                        if (!tunnelReady.isCompleted) tunnelReady.completeExceptionally(e)
                        webSocket.close(1011, "tunnel error")
                        try { sock.close() } catch (_: Exception) {}
                    }
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    if (!tunnelReady.isCompleted) tunnelReady.completeExceptionally(t)
                    try { sock.close() } catch (_: Exception) {}
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    if (!tunnelReady.isCompleted) {
                        tunnelReady.completeExceptionally(IllegalStateException("Relay closed before ready ($code)"))
                    }
                    try { sock.close() } catch (_: Exception) {}
                }
            }

            val ws = httpClient.newWebSocket(Request.Builder().url(wsUrl).build(), listener)
            try {
                val (_, transport) = withTimeout(15_000L) { tunnelReady.await() }
                val buf = ByteArray(Tunnel.Transport.MAX_DATA)
                val input = sock.getInputStream()
                while (scope.isActive && !sock.isClosed) {
                    val read = input.read(buf)
                    if (read <= 0) break
                    val record = transport.seal(buf.copyOf(read))
                    if (!ws.send(Tunnel.Frame.encode(record).toByteString())) break
                }
                try {
                    ws.send(Tunnel.Frame.encode(transport.sealClose()).toByteString())
                } catch (_: Exception) {}
            } catch (_: Exception) {
                // Socket or tunnel closed.
            } finally {
                ws.close(1000, "done")
            }
        }
    }

    override fun close() {
        scope.cancel()
        try { serverSocket.close() } catch (_: Exception) {}
    }

    @Serializable
    private data class RelayControlMessage(
        val challenge: String? = null,
        val status: String? = null,
        val error: String? = null,
    )

    companion object {
        fun buildDialUrl(endpoint: String, routeBytes: ByteArray): String {
            val base = endpoint.trimEnd('/')
                .replaceFirst("https://", "wss://")
                .replaceFirst("http://", "ws://")
            return "$base/v1/dial/${Base64Url.encode(routeBytes)}"
        }

        private val sharedRelayHttpClient: OkHttpClient by lazy {
            OkHttpClient.Builder()
                .connectTimeout(10, TimeUnit.SECONDS)
                .readTimeout(0, TimeUnit.SECONDS)
                .pingInterval(25, TimeUnit.SECONDS)
                .build()
        }
    }
}
