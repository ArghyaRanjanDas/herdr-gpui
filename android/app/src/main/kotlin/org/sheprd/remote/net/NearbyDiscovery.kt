package org.sheprd.remote.net

import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.ParcelUuid
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.sheprd.nearby.NearbyComputer
import org.sheprd.nearby.NearbySas
import java.util.UUID

/**
 * Discovers computers advertising Sheprd nearby over:
 * 1. LAN mDNS via Android `NsdManager` (`_herdr-remote._tcp.`)
 * 2. Bluetooth LE via `BluetoothLeScanner` (Service UUID `DD750B9A-9568-4FC3-B357-B7515AE46DED`)
 */
class NearbyDiscovery(private val context: Context) {
    private val _computers = MutableStateFlow<List<NearbyComputer>>(emptyList())
    val computers: StateFlow<List<NearbyComputer>> = _computers.asStateFlow()

    private val nsdManager: NsdManager? = context.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private var nsdListener: NsdManager.DiscoveryListener? = null
    private var bleCallback: ScanCallback? = null
    private val discovered = LinkedHashMap<String, NearbyComputer>()

    fun startMdns() {
        if (nsdListener != null || nsdManager == null) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) { stopMdns() }
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) { stopMdns() }

            @Suppress("DEPRECATION")
            override fun onServiceFound(serviceInfo: NsdServiceInfo) {
                try {
                    nsdManager.resolveService(
                        serviceInfo,
                        object : NsdManager.ResolveListener {
                            override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {}
                            override fun onServiceResolved(info: NsdServiceInfo) {
                                val host = info.host?.hostAddress ?: return
                                val txt = info.attributes.mapValues { (_, bytes) -> bytes?.decodeToString().orEmpty() }
                                val pc = NearbyComputer.fromTxt(
                                    record = txt,
                                    name = info.serviceName,
                                    route = NearbyComputer.Route.Network(host, info.port),
                                ) ?: return
                                synchronized(discovered) {
                                    discovered[pc.id] = pc
                                    _computers.value = discovered.values.toList()
                                }
                            }
                        },
                    )
                } catch (_: Exception) {
                }
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) {
                synchronized(discovered) {
                    discovered.values.removeAll {
                        it.route is NearbyComputer.Route.Network && it.name == serviceInfo.serviceName
                    }
                    _computers.value = discovered.values.toList()
                }
            }
        }
        nsdListener = listener
        try {
            nsdManager.discoverServices(NearbySas.MDNS_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (_: Exception) {
            nsdListener = null
        }
    }

    fun stopMdns() {
        val listener = nsdListener ?: return
        nsdListener = null
        try {
            nsdManager?.stopServiceDiscovery(listener)
        } catch (_: Exception) {
        }
    }

    @SuppressLint("MissingPermission")
    fun startBluetoothScan() {
        if (bleCallback != null) return
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return
        val adapter: BluetoothAdapter = manager.adapter ?: return
        if (!adapter.isEnabled) return
        val scanner = adapter.bluetoothLeScanner ?: return

        val filter = ScanFilter.Builder()
            .setServiceUuid(ParcelUuid(UUID.fromString(NearbySas.BLE_SERVICE_UUID)))
            .build()
        val settings = ScanSettings.Builder()
            .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
            .build()

        val callback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val device = result.device ?: return
                val name = result.scanRecord?.deviceName ?: device.name ?: "Sheprd Computer"
                val addr = device.address ?: return
                val fpPrefix = addr.replace(":", "").uppercase().padEnd(16, '0').take(16)
                val pc = NearbyComputer(
                    name = name,
                    fingerprintPrefix = fpPrefix,
                    pairing = true,
                    route = NearbyComputer.Route.Bluetooth(addr),
                )
                synchronized(discovered) {
                    discovered[pc.id] = pc
                    _computers.value = discovered.values.toList()
                }
            }
        }
        bleCallback = callback
        try {
            scanner.startScan(listOf(filter), settings, callback)
        } catch (_: SecurityException) {
            bleCallback = null
        }
    }

    @SuppressLint("MissingPermission")
    fun stopBluetoothScan() {
        val cb = bleCallback ?: return
        bleCallback = null
        try {
            val manager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
            manager?.adapter?.bluetoothLeScanner?.stopScan(cb)
        } catch (_: Exception) {
        }
    }

    fun stopAll() {
        stopMdns()
        stopBluetoothScan()
    }
}
