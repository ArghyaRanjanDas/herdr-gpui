package org.sheprd.remote.ui.pairing

import android.Manifest
import android.content.pm.PackageManager
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Bluetooth
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Wifi
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BinaryBitmap
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import org.sheprd.nearby.NearbyComputer
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.PairingState
import org.sheprd.remote.ui.theme.SheprdColors
import java.util.concurrent.Executors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PairSheet(
    fleet: FleetController,
    onDismiss: () -> Unit,
) {
    val pairingState by fleet.pairing.collectAsState()
    val nearbyComputers by fleet.nearby.computers.collectAsState()
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current

    var mode by remember { mutableIntStateOf(0) } // 0 = QR, 1 = Link, 2 = Nearby
    var linkText by remember { mutableStateOf("") }
    var hasCameraPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED,
        )
    }

    val cameraLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        hasCameraPermission = granted
    }

    DisposableEffect(Unit) {
        fleet.nearby.startMdns()
        onDispose {
            fleet.nearby.stopAll()
            fleet.resetPairing()
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Pair a Computer", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                IconButton(onClick = onDismiss) { Icon(Icons.Default.Close, contentDescription = "Close") }
            }

            when (val st = pairingState) {
                is PairingState.Claiming -> {
                    Column(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 32.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        CircularProgressIndicator()
                        Text("Connecting to ${st.origin}…", style = MaterialTheme.typography.bodyMedium)
                    }
                }

                is PairingState.WaitingApproval -> {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
                    ) {
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text("Confirm this 6-digit code on your computer", style = MaterialTheme.typography.titleSmall)
                            Text(
                                text = st.code.chunked(3).joinToString(" "),
                                style = MaterialTheme.typography.displayMedium.copy(
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.Bold,
                                    letterSpacing = 4.sp,
                                ),
                            )
                            Text("Choose Allow in Sheprd's pairing dialog on your computer.", style = MaterialTheme.typography.bodySmall)
                            CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.dp)
                        }
                    }
                }

                is PairingState.Paired -> {
                    Column(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(Icons.Default.CheckCircle, contentDescription = null, tint = SheprdColors.StatusDone, modifier = Modifier.size(48.dp))
                        Text("Paired with ${st.computer.name}", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                        Button(onClick = onDismiss) { Text("Done") }
                    }
                }

                is PairingState.Failed -> {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("Pairing failed", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onErrorContainer)
                            Text(st.message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onErrorContainer)
                            TextButton(onClick = { fleet.resetPairing() }) { Text("Try Again") }
                        }
                    }
                }

                PairingState.Idle -> {
                    Text(
                        "In Sheprd on your computer, open Remote Control → Pair Device.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )

                    val tabs = listOf("Scan QR", "Paste Link", "Nearby (${nearbyComputers.size})")
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        tabs.forEachIndexed { idx, label ->
                            SegmentedButton(
                                selected = mode == idx,
                                onClick = { mode = idx },
                                shape = SegmentedButtonDefaults.itemShape(idx, tabs.size),
                            ) { Text(label, maxLines = 1) }
                        }
                    }

                    when (mode) {
                        0 -> {
                            if (hasCameraPermission) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(260.dp)
                                        .clip(MaterialTheme.shapes.large),
                                ) {
                                    QrScannerPreview(
                                        onCodeScanned = { code ->
                                            if (code.contains("/pair#")) fleet.pairWithLink(code)
                                        },
                                    )
                                }
                            } else {
                                Surface(
                                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                    shape = MaterialTheme.shapes.large,
                                    modifier = Modifier.fillMaxWidth().height(180.dp),
                                ) {
                                    Column(
                                        modifier = Modifier.fillMaxSize().padding(16.dp),
                                        verticalArrangement = Arrangement.Center,
                                        horizontalAlignment = Alignment.CenterHorizontally,
                                    ) {
                                        Icon(Icons.Default.QrCodeScanner, contentDescription = null, modifier = Modifier.size(36.dp))
                                        Spacer(Modifier.height(8.dp))
                                        Button(onClick = { cameraLauncher.launch(Manifest.permission.CAMERA) }) {
                                            Text("Allow Camera to Scan QR")
                                        }
                                    }
                                }
                            }
                        }

                        1 -> {
                            OutlinedTextField(
                                value = linkText,
                                onValueChange = { linkText = it },
                                label = { Text("Pairing link (https://…/pair#t=…&fp=…)") },
                                modifier = Modifier.fillMaxWidth(),
                                minLines = 2,
                                maxLines = 4,
                                trailingIcon = {
                                    IconButton(onClick = { clipboard.getText()?.text?.let { linkText = it } }) {
                                        Icon(Icons.Default.ContentPaste, contentDescription = "Paste")
                                    }
                                },
                            )
                            Button(
                                onClick = { fleet.pairWithLink(linkText) },
                                enabled = linkText.isNotBlank(),
                                modifier = Modifier.fillMaxWidth(),
                            ) { Text("Pair Computer") }
                        }

                        2 -> {
                            LaunchedEffect(Unit) { fleet.nearby.startBluetoothScan() }
                            if (nearbyComputers.isEmpty()) {
                                Text(
                                    "Looking over Wi-Fi (_herdr-remote._tcp) and Bluetooth LE… Keep the Pair Device dialog open on your computer.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(vertical = 20.dp),
                                )
                            } else {
                                LazyColumn(
                                    modifier = Modifier.fillMaxWidth().height(200.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    items(nearbyComputers, key = { it.id }) { pc ->
                                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                                            Row(
                                                modifier = Modifier.fillMaxWidth().padding(12.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                                            ) {
                                                Icon(
                                                    if (pc.route is NearbyComputer.Route.Bluetooth) Icons.Default.Bluetooth else Icons.Default.Wifi,
                                                    contentDescription = null,
                                                )
                                                Column(Modifier.weight(1f)) {
                                                    Text(pc.name, style = MaterialTheme.typography.titleSmall)
                                                    Text("FP ${pc.fingerprintPrefix.take(8)}", style = MaterialTheme.typography.labelSmall, fontFamily = FontFamily.Monospace)
                                                }
                                                FilledTonalButton(onClick = { mode = 0 }) { Text("Scan QR") }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun QrScannerPreview(onCodeScanned: (String) -> Unit) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var dispatched by remember { mutableStateOf(false) }
    val executor = remember { Executors.newSingleThreadExecutor() }

    DisposableEffect(Unit) {
        onDispose { executor.shutdown() }
    }

    AndroidView(
        factory = { ctx ->
            val previewView = PreviewView(ctx)
            val providerFuture = ProcessCameraProvider.getInstance(ctx)
            providerFuture.addListener(
                {
                    val provider = providerFuture.get()
                    val preview = Preview.Builder().build().also { it.surfaceProvider = previewView.surfaceProvider }
                    val reader = MultiFormatReader()
                    @Suppress("DEPRECATION")
                    val analysis = ImageAnalysis.Builder()
                        .setTargetResolution(Size(960, 720))
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .build()
                    analysis.setAnalyzer(executor) { imageProxy ->
                        try {
                            if (!dispatched) {
                                val buffer = imageProxy.planes[0].buffer
                                val bytes = ByteArray(buffer.remaining())
                                buffer.get(bytes)
                                val source = PlanarYUVLuminanceSource(
                                    bytes,
                                    imageProxy.width,
                                    imageProxy.height,
                                    0,
                                    0,
                                    imageProxy.width,
                                    imageProxy.height,
                                    false,
                                )
                                val result = runCatching { reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))) }.getOrNull()
                                if (result?.text != null) {
                                    dispatched = true
                                    previewView.post { onCodeScanned(result.text) }
                                }
                            }
                        } finally {
                            imageProxy.close()
                        }
                    }
                    runCatching {
                        provider.unbindAll()
                        provider.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
                    }
                },
                ContextCompat.getMainExecutor(ctx),
            )
            previewView
        },
        modifier = Modifier.fillMaxSize(),
    )
}
