package com.roxifile.mesh

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.net.Uri
import android.os.Bundle
import android.transition.TransitionManager
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.lifecycleScope
import com.google.android.material.button.MaterialButton
import com.google.android.material.card.MaterialCardView
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.materialswitch.MaterialSwitch
import com.google.android.material.progressindicator.LinearProgressIndicator
import com.google.android.material.textfield.TextInputEditText
import com.google.android.material.textfield.TextInputLayout
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Clean Material 3 companion for RoxiFile Storage Mesh:
 * QR Code scan pairing, 1-tap `roxifile://pair?...` deep-link & clipboard pairing,
 * collapsible manual setup, SAF folder confinement, and battery/Wi-Fi-aware SAF sync.
 */
class MainActivity : AppCompatActivity() {

    private lateinit var rootContainer: LinearLayout
    private lateinit var statusBadge: TextView
    private lateinit var statusBanner: TextView
    private lateinit var busyIndicator: LinearProgressIndicator

    private lateinit var connectCard: MaterialCardView
    private lateinit var scanQrButton: MaterialButton
    private lateinit var pasteLinkButton: MaterialButton
    private lateinit var toggleManualButton: MaterialButton
    private lateinit var manualSection: LinearLayout
    private lateinit var serverInput: TextInputEditText
    private lateinit var codeInput: TextInputEditText
    private lateinit var nameInput: TextInputEditText
    private lateinit var testButton: MaterialButton
    private lateinit var pairButton: MaterialButton

    private lateinit var connectedCard: MaterialCardView
    private lateinit var connectedDeviceTitle: TextView
    private lateinit var connectedServerText: TextView
    private lateinit var powerChipText: TextView
    private lateinit var switchServerButton: MaterialButton
    private lateinit var testConnectedButton: MaterialButton
    private lateinit var syncButton: MaterialButton

    private lateinit var wifiSwitch: MaterialSwitch
    private lateinit var sharedFolderText: TextView
    private lateinit var powerSummaryText: TextView
    private lateinit var pickFolderButton: MaterialButton

    private lateinit var toggleLogButton: MaterialButton
    private lateinit var clearLogButton: MaterialButton
    private lateinit var logOutput: TextView

    private val logs = ArrayList<String>()
    private var logExpanded = false
    private var manualExpanded = false

    private val qrScannerLauncher = registerForActivityResult(ScanContract()) { result ->
        val raw = result.contents
        if (raw.isNullOrBlank()) {
            appendLog("QR scan cancelled.")
            return@registerForActivityResult
        }
        val parsed = PairingLinkParser.parse(raw)
        if (parsed == null) {
            setBadge("Invalid QR", BadgeTone.ERR)
            showBanner("This QR code is not a valid RoxiFile pairing link (roxifile://pair?...).")
            appendLog("Rejected QR payload: not a roxifile://pair link.")
            return@registerForActivityResult
        }
        applyParsedPairing(parsed, autoSubmit = true)
    }

    private val pickFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            contentResolver.takePersistableUriPermission(uri, flags)
            getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(MeshPowerWorker.KEY_SHARED_TREE_URI, uri.toString())
                .apply()
            sharedFolderText.text = SafStorageBridge.friendlyTreeLabel(uri.toString())
            appendLog("Selected SAF folder: ${SafStorageBridge.friendlyTreeLabel(uri.toString())}")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        rootContainer = findViewById(R.id.rootContainer)
        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val pad = (20 * resources.displayMetrics.density).toInt()
            view.setPadding(pad + bars.left, pad + bars.top, pad + bars.right, pad + bars.bottom)
            insets
        }

        statusBadge = findViewById(R.id.statusBadge)
        statusBanner = findViewById(R.id.statusBanner)
        busyIndicator = findViewById(R.id.busyIndicator)

        connectCard = findViewById(R.id.connectCard)
        scanQrButton = findViewById(R.id.scanQrButton)
        pasteLinkButton = findViewById(R.id.pasteLinkButton)
        toggleManualButton = findViewById(R.id.toggleManualButton)
        manualSection = findViewById(R.id.manualSection)
        serverInput = findViewById(R.id.serverInput)
        codeInput = findViewById(R.id.codeInput)
        nameInput = findViewById(R.id.nameInput)
        testButton = findViewById(R.id.testConnectionButton)
        pairButton = findViewById(R.id.pairButton)

        connectedCard = findViewById(R.id.connectedCard)
        connectedDeviceTitle = findViewById(R.id.connectedDeviceTitle)
        connectedServerText = findViewById(R.id.connectedServerText)
        powerChipText = findViewById(R.id.powerChipText)
        switchServerButton = findViewById(R.id.switchServerButton)
        testConnectedButton = findViewById(R.id.testConnectedButton)
        syncButton = findViewById(R.id.syncButton)

        wifiSwitch = findViewById(R.id.wifiSwitch)
        sharedFolderText = findViewById(R.id.sharedFolderText)
        powerSummaryText = findViewById(R.id.powerSummaryText)
        pickFolderButton = findViewById(R.id.pickFolderButton)

        toggleLogButton = findViewById(R.id.toggleLogButton)
        clearLogButton = findViewById(R.id.clearLogButton)
        logOutput = findViewById(R.id.logOutput)

        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        val minBattery = prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20)
        val wifiOnly = prefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        NativeMeshBridge.init(minBattery, wifiOnly)

        serverInput.setText(prefs.getString(MeshPowerWorker.KEY_SERVER_URL, ""))
        nameInput.setText(prefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, null) ?: android.os.Build.MODEL)
        wifiSwitch.isChecked = wifiOnly

        val savedTree = prefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
        sharedFolderText.text = savedTree?.let { SafStorageBridge.friendlyTreeLabel(it) } ?: "No folder selected yet"

        refreshConnectionStateUi()
        refreshPowerSummary()
        handleDeepLinkIntent(intent)

        scanQrButton.setOnClickListener { launchQrScanner() }
        pasteLinkButton.setOnClickListener { openLinkPasteDialog() }

        toggleManualButton.setOnClickListener {
            TransitionManager.beginDelayedTransition(rootContainer)
            manualExpanded = !manualExpanded
            manualSection.visibility = if (manualExpanded) View.VISIBLE else View.GONE
        }

        switchServerButton.setOnClickListener {
            TransitionManager.beginDelayedTransition(rootContainer)
            connectCard.visibility = if (connectCard.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        }

        wifiSwitch.setOnCheckedChangeListener { _, checked ->
            prefs.edit().putBoolean(MeshPowerWorker.KEY_WIFI_ONLY, checked).apply()
            NativeMeshBridge.init(prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20), checked)
            MeshPowerWorker.schedule(applicationContext, checked)
            appendLog("Updated Wi-Fi-only bulk sync: $checked")
        }

        pickFolderButton.setOnClickListener { pickFolderLauncher.launch(null) }

        toggleLogButton.setOnClickListener {
            TransitionManager.beginDelayedTransition(rootContainer)
            logExpanded = !logExpanded
            logOutput.visibility = if (logExpanded) View.VISIBLE else View.GONE
            clearLogButton.visibility = if (logExpanded) View.VISIBLE else View.GONE
            toggleLogButton.text = if (logExpanded) "Hide" else "Show"
        }

        clearLogButton.setOnClickListener {
            logs.clear()
            logOutput.text = "No activity yet."
        }

        testButton.setOnClickListener {
            val srv = serverInput.text?.toString()?.trim()?.trimEnd('/') ?: ""
            runServerProbe(srv)
        }

        testConnectedButton.setOnClickListener {
            val srv = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, "")?.trim()?.trimEnd('/') ?: ""
            runServerProbe(srv)
        }

        pairButton.setOnClickListener {
            val srv = serverInput.text?.toString()?.trim()?.trimEnd('/') ?: ""
            val code = codeInput.text?.toString()?.trim() ?: ""
            val devName = nameInput.text?.toString()?.trim().orEmpty().ifEmpty { android.os.Build.MODEL }
            if (srv.isEmpty() || code.isEmpty()) {
                setBadge("Missing Fields", BadgeTone.ERR)
                showBanner("Enter both Server URL and Pairing Code, or scan a QR code.")
                return@setOnClickListener
            }
            performPair(srv, code, devName)
        }

        syncButton.setOnClickListener { runSyncNow() }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleDeepLinkIntent(intent)
    }

    private fun handleDeepLinkIntent(incoming: Intent?) {
        val rawUri = incoming?.data?.toString() ?: return
        val parsed = PairingLinkParser.parse(rawUri) ?: return
        applyParsedPairing(parsed, autoSubmit = false)
        showBanner("Pairing link loaded for ${PairingLinkParser.friendlyServerHost(parsed.serverUrl)}. Tap Pair Device to connect.")
    }

    private fun applyParsedPairing(parsed: ParsedPairingLink, autoSubmit: Boolean) {
        val devName = parsed.deviceName
            ?: nameInput.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }
            ?: android.os.Build.MODEL

        serverInput.setText(parsed.serverUrl)
        codeInput.setText(parsed.pairingCode)
        nameInput.setText(devName)

        TransitionManager.beginDelayedTransition(rootContainer)
        connectCard.visibility = View.VISIBLE
        if (!autoSubmit) {
            manualExpanded = true
            manualSection.visibility = View.VISIBLE
        } else {
            performPair(parsed.serverUrl, parsed.pairingCode, devName)
        }
    }

    private fun launchQrScanner() {
        val opts = ScanOptions().apply {
            setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            setPrompt("Point your camera at the RoxiFile pairing QR code")
            setBeepEnabled(false)
            setOrientationLocked(true)
        }
        qrScannerLauncher.launch(opts)
    }

    private fun openLinkPasteDialog() {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        val clipText = clipboard?.primaryClip?.getItemAt(0)?.text?.toString().orEmpty()
        val detected = PairingLinkParser.parse(clipText)

        val container = FrameLayout(this)
        val padPx = (20 * resources.displayMetrics.density).toInt()
        container.setPadding(padPx, padPx / 2, padPx, 0)

        val inputLayout = TextInputLayout(this).apply {
            hint = "roxifile://pair?server=...&code=rxp_..."
        }
        val edit = TextInputEditText(this).apply {
            setText(if (detected != null) clipText.trim() else "")
            setSingleLine(false)
            maxLines = 4
            textSize = 13f
        }
        inputLayout.addView(edit)
        container.addView(inputLayout)

        MaterialAlertDialogBuilder(this)
            .setTitle(if (detected != null) "Connect with Pairing Link" else "Paste Pairing Link")
            .setMessage(
                if (detected != null) {
                    "Detected server: ${PairingLinkParser.friendlyServerHost(detected.serverUrl)}"
                } else {
                    "Copy the Pairing Link from Storage Network on the web and paste it below."
                },
            )
            .setView(container)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Connect") { _, _ ->
                val raw = edit.text?.toString().orEmpty()
                val parsed = PairingLinkParser.parse(raw)
                if (parsed == null) {
                    setBadge("Invalid Link", BadgeTone.ERR)
                    showBanner("Link must look like roxifile://pair?server=http(s)://...&code=rxp_...")
                } else {
                    applyParsedPairing(parsed, autoSubmit = true)
                }
            }
            .show()
    }

    private fun performPair(serverUrl: String, pairingCode: String, deviceName: String) {
        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        lifecycleScope.launch {
            setBusy(true, "Connecting to ${PairingLinkParser.friendlyServerHost(serverUrl)} ...")
            appendLog("POST $serverUrl/api/v1/mesh/pair (device=$deviceName)")
            val res = withContext(Dispatchers.IO) { NativeMeshBridge.pair(serverUrl, pairingCode, deviceName) }
            setBusy(false)
            if (res.ok && res.authToken != null) {
                prefs.edit()
                    .putString(MeshPowerWorker.KEY_SERVER_URL, serverUrl)
                    .putString(MeshPowerWorker.KEY_AUTH_TOKEN, res.authToken)
                    .putString(MeshPowerWorker.KEY_DEVICE_NAME, res.deviceName ?: deviceName)
                    .apply()
                MeshPowerWorker.schedule(applicationContext, wifiSwitch.isChecked)
                codeInput.setText("")
                manualExpanded = false
                manualSection.visibility = View.GONE
                refreshConnectionStateUi()
                showBanner("Connected as ${res.deviceName ?: deviceName}.")
                appendLog("Paired OK: device_id=${res.deviceId}")
            } else {
                setBadge("Pair Failed", BadgeTone.ERR)
                showBanner("Connection failed: ${res.error ?: "check URL and pairing code"}")
                appendLog("Pair failed: ${res.error ?: "unknown error"}")
            }
        }
    }

    private fun runServerProbe(srv: String) {
        if (srv.isEmpty()) {
            setBadge("Missing URL", BadgeTone.ERR)
            showBanner("Please enter a Server URL first.")
            return
        }
        lifecycleScope.launch {
            setBusy(true, "Testing connection to ${PairingLinkParser.friendlyServerHost(srv)} ...")
            appendLog("GET $srv/up ...")
            val probe = withContext(Dispatchers.IO) { probeServerHealth(srv) }
            setBusy(false)
            if (probe.ok) {
                refreshConnectionStateUi()
                showBanner("Server reachable (HTTP ${probe.statusCode}) in ${probe.elapsedMs} ms.")
                appendLog("OK HTTP ${probe.statusCode} in ${probe.elapsedMs} ms")
            } else {
                setBadge("Unreachable", BadgeTone.ERR)
                showBanner("Server unreachable: ${probe.message}")
                appendLog("FAILED (${probe.elapsedMs} ms): ${probe.message}")
                if (!logExpanded) {
                    logExpanded = true
                    logOutput.visibility = View.VISIBLE
                    clearLogButton.visibility = View.VISIBLE
                    toggleLogButton.text = "Hide"
                }
            }
        }
    }

    private fun runSyncNow() {
        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        val srv = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, "") ?: ""
        val tok = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, "") ?: ""
        if (srv.isEmpty() || tok.isEmpty()) {
            setBadge("Not Paired", BadgeTone.WARN)
            showBanner("Pair this device first before syncing.")
            return
        }
        lifecycleScope.launch {
            setBusy(true, "Syncing with ${PairingLinkParser.friendlyServerHost(srv)} ...")
            val power = refreshPowerSummary()
            appendLog("Sync (wifi=${power.onWifi}, battery=${power.batteryPercent}%, charging=${power.charging})")
            val res = withContext(Dispatchers.IO) { NativeMeshBridge.syncCycle(applicationContext, srv, tok, power) }
            var syncedSummary = ""
            if (res.ok) {
                val treeUri = prefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
                if (treeUri != null) {
                    val policyManifest = withContext(Dispatchers.IO) {
                        NativeMeshBridge.photoBackupPolicy(applicationContext, srv, tok)
                    }
                    if (policyManifest.ok && policyManifest.policies.isNotEmpty()) {
                        val entries = withContext(Dispatchers.IO) {
                            SafStorageBridge.walkIndexedEntries(applicationContext, treeUri)
                        }
                        var totalUpserted = 0
                        for (policy in policyManifest.policies) {
                            val powerOk = policy.enabled &&
                                (!policy.wifiOnly || power.onWifi) &&
                                (!policy.chargingOnly || power.charging) &&
                                power.batteryPercent >= policy.minBatteryPercent
                            if (powerOk && entries.isNotEmpty()) {
                                val idxRes = withContext(Dispatchers.IO) {
                                    NativeMeshBridge.syncIndex(applicationContext, srv, tok, policy.sourceRootId, entries)
                                }
                                if (idxRes.ok) {
                                    totalUpserted += idxRes.upserted
                                }
                            }
                        }
                        syncedSummary = " · ${policyManifest.policies.size} backup rules · $totalUpserted indexed"
                        appendLog("Policies=${policyManifest.policies.size}, SAF indexed=$totalUpserted")
                    }
                }
            }
            setBusy(false)
            if (res.ok) {
                setBadge("Online", BadgeTone.OK)
                showBanner("Synced OK · transfers: ${res.activeTransfers}$syncedSummary")
                appendLog("Sync OK: active=${res.activeTransfers}, sleep=${res.dozeSleepSecs}s")
            } else {
                setBadge("Sync Skipped", BadgeTone.WARN)
                showBanner("Sync skipped: ${res.error}")
                appendLog("Sync skipped: ${res.error}")
            }
            if (NativeMeshBridge.shouldHoldForeground(res.activeTransfers)) {
                MeshTransferForegroundService.startForActiveTransfers(applicationContext)
            }
        }
    }

    private fun refreshConnectionStateUi() {
        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        val devName = prefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, null)
        val srv = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, null)
        val tok = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, null)

        TransitionManager.beginDelayedTransition(rootContainer)
        if (!devName.isNullOrBlank() && !srv.isNullOrBlank() && !tok.isNullOrBlank()) {
            setBadge("Connected", BadgeTone.OK)
            connectedDeviceTitle.text = devName
            connectedServerText.text = PairingLinkParser.friendlyServerHost(srv)
            connectedCard.visibility = View.VISIBLE
            connectCard.visibility = View.GONE
        } else {
            setBadge("Ready", BadgeTone.WARN)
            connectedCard.visibility = View.GONE
            connectCard.visibility = View.VISIBLE
        }
    }

    private fun refreshPowerSummary(): DevicePowerSnapshot {
        val power = DevicePowerReader.snapshot(applicationContext)
        val net = if (power.onWifi) "Wi-Fi" else "Metered / Offline"
        val chg = if (power.charging) "charging" else "battery"
        powerChipText.text = "$net · ${power.batteryPercent}% ($chg)"
        powerSummaryText.text = "Device status: $net · ${power.batteryPercent}% ($chg)"
        return power
    }

    private fun showBanner(message: String) {
        statusBanner.text = message
        statusBanner.visibility = View.VISIBLE
    }

    private fun setBusy(busy: Boolean, bannerMessage: String? = null) {
        busyIndicator.visibility = if (busy) View.VISIBLE else View.GONE
        scanQrButton.isEnabled = !busy
        pasteLinkButton.isEnabled = !busy
        testButton.isEnabled = !busy
        pairButton.isEnabled = !busy
        pickFolderButton.isEnabled = !busy
        syncButton.isEnabled = !busy
        testConnectedButton.isEnabled = !busy
        if (bannerMessage != null) {
            showBanner(bannerMessage)
        }
    }

    private enum class BadgeTone { OK, WARN, ERR }

    private fun setBadge(text: String, tone: BadgeTone) {
        statusBadge.text = text
        val (bgRes, fgRes) = when (tone) {
            BadgeTone.OK -> R.color.roxi_badge_ok_bg to R.color.roxi_badge_ok_fg
            BadgeTone.WARN -> R.color.roxi_badge_warn_bg to R.color.roxi_badge_warn_fg
            BadgeTone.ERR -> R.color.roxi_badge_err_bg to R.color.roxi_badge_err_fg
        }
        statusBadge.backgroundTintList = ColorStateList.valueOf(ContextCompat.getColor(this, bgRes))
        statusBadge.setTextColor(ContextCompat.getColor(this, fgRes))
    }

    private fun appendLog(line: String) {
        val stamp = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
        logs.add("[$stamp] $line")
        if (logs.size > 60) {
            logs.removeAt(0)
        }
        logOutput.text = logs.joinToString("\n")
    }

    private data class ProbeResult(val ok: Boolean, val statusCode: Int, val elapsedMs: Long, val message: String)

    private fun probeServerHealth(baseUrl: String): ProbeResult {
        val start = System.currentTimeMillis()
        return try {
            val target = URL("$baseUrl/up")
            val host = target.host.lowercase(Locale.US)
            val isLanOrLocal = host == "localhost" || host == "127.0.0.1" || host.endsWith(".local") ||
                host.startsWith("192.168.") || host.startsWith("10.") || host.startsWith("172.")
            val conn = (if (isLanOrLocal) target.openConnection(Proxy.NO_PROXY) else target.openConnection()) as HttpURLConnection
            conn.connectTimeout = 5000
            conn.readTimeout = 5000
            conn.requestMethod = "GET"
            val code = conn.responseCode
            conn.disconnect()
            val elapsed = System.currentTimeMillis() - start
            ProbeResult(code in 200..299, code, elapsed, "HTTP $code")
        } catch (err: Exception) {
            val elapsed = System.currentTimeMillis() - start
            ProbeResult(false, 0, elapsed, "${err.javaClass.simpleName}: ${err.message ?: "connection error"}")
        }
    }
}
