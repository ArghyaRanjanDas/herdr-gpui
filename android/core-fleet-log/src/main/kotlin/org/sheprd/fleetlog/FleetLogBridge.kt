package org.sheprd.fleetlog

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import org.sheprd.model.SheprdJson

/**
 * Kotlin/JNI bridge to `crates/sheprd-fleet-ffi` (`sheprd_fleet_call` / `sheprd_fleet_free`).
 *
 * When the native shared library (`libsheprd_fleet_ffi.so`, built by `android/tools/build-fleet-ffi.sh`)
 * is packaged in `app/src/main/jniLibs/<abi>/`, calls execute through the exact Rust fleet log reducer
 * so Android replays the signed fleet log with the same rules as macOS, Linux, Windows, and iOS.
 */
object FleetLogNative {
    @Volatile
    private var loaded: Boolean = false

    val isAvailable: Boolean
        get() {
            if (loaded) return true
            return try {
                System.loadLibrary("sheprd_fleet_ffi")
                loaded = true
                true
            } catch (_: UnsatisfiedLinkError) {
                false
            }
        }

    external fun nativeCall(requestJson: ByteArray): ByteArray

    fun call(requestJson: String): String {
        if (!isAvailable) {
            return """{"error":{"kind":"unavailable","message":"libsheprd_fleet_ffi.so not bundled in this build"}}"""
        }
        return nativeCall(requestJson.toByteArray(Charsets.UTF_8)).decodeToString()
    }
}

@Serializable
data class FleetMember(
    val id: String,
    val name: String,
    val kind: String = "computer",
    val active: Boolean = true,
)

@Serializable
data class FleetView(
    @SerialName("fleet_id") val fleetId: String = "",
    val members: List<FleetMember> = emptyList(),
    val seq: Long = 0L,
)

@Serializable
data class FleetStatus(
    val admitted: Boolean = false,
    val pending: Boolean = false,
    val view: FleetView? = null,
    val error: String? = null,
) {
    val summary: String
        get() = when {
            admitted -> {
                val n = view?.members?.size ?: 0
                if (n == 1) "1 member" else "$n members"
            }
            pending -> "Waiting"
            else -> "Not joined"
        }

    companion object {
        fun parse(json: String): FleetStatus =
            try {
                SheprdJson.decodeFromString(json)
            } catch (_: Exception) {
                FleetStatus(error = "Could not parse fleet status")
            }
    }
}
