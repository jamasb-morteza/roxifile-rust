package com.roxifile.mesh

import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.lifecycleScope
import com.google.android.material.button.MaterialButton
import com.google.android.material.materialswitch.MaterialSwitch
import com.google.android.material.progressindicator.LinearProgressIndicator
import com.google.android.material.textfield.TextInputEditText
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
 * Battery-first Material 3 Kotlin shell for RoxiFile Storage Mesh:
 * pairing (manual or `roxifile://pair?...` deep link), live server reachability probe,
 * SAF folder confinement, Wi-Fi/battery policy, on-demand sync, and toggleable activity logs.
 */
class MainActivity : AppCompatActivity() {

    private lateinit var serverInput: TextInputEditText
    private lateinit var codeInput: TextInputEditText
    private lateinit var nameInput: TextInputEditText
    private lateinit var statusBadge: TextView
    private lateinit var statusBanner: TextView
    private lateinit var powerSummaryText: TextView
    private lateinit var sharedFolderText: TextView
    private lateinit var busyIndicator: LinearProgressIndicator
    private lateinit var testButton: MaterialButton
    private lateinit var pairButton: MaterialButton
    private lateinit var pickFolderButton: MaterialButton
    private lateinit var syncButton: MaterialButton
    private lateinit var toggleLogButton: MaterialButton
    private lateinit var clearLogButton: MaterialButton
    private lateinit var logOutput: TextView

    private val logs = ArrayList<String>()
    private var logExpanded = false

    private val pickFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            contentResolver.takePersistableUriPermission(uri, flags)
            getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(MeshPowerWorker.KEY_SHARED_TREE_URI, uri.toString())
                .apply()
            sharedFolderText.text = uri.toString()
            appendLog("Selected SAF folder: $uri")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        val rootContainer = findViewById<LinearLayout>(R.id.rootContainer)
        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val pad = (16 * resources.displayMetrics.density).toInt()
            view.setPadding(pad + bars.left, pad + bars.top, pad + bars.right, pad + bars.bottom)
            insets
        }

        serverInput = findViewById(R.id.serverInput)
        codeInput = findViewById(R.id.codeInput)
        nameInput = findViewById(R.id.nameInput)
        statusBadge = findViewById(R.id.statusBadge)
        statusBanner = findViewById(R.id.statusBanner)
        powerSummaryText = findViewById(R.id.powerSummaryText)
        sharedFolderText = findViewById(R.id.sharedFolderText)
        busyIndicator = findViewById(R.id.busyIndicator)
        testButton = findViewById(R.id.testConnectionButton)
        pairButton = findViewById(R.id.pairButton)
        pickFolderButton = findViewById(R.id.pickFolderButton)
        syncButton = findViewById(R.id.syncButton)
        toggleLogButton = findViewById(R.id.toggleLogButton)
        clearLogButton = findViewById(R.id.clearLogButton)
        logOutput = findViewById(R.id.logOutput)
        val wifiSwitch = findViewById<MaterialSwitch>(R.id.wifiSwitch)

        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        val minBattery = prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20)
        val wifiOnly = prefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        NativeMeshBridge.init(minBattery, wifiOnly)

        val pairedName = prefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, null)
        val pairedToken = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, null)
        if (pairedName != null && pairedToken != null) {
            setBadge("Paired", BadgeTone.OK)
            statusBanner.text = "Paired as $pairedName. Ready to share and sync."
        } else {
            setBadge("Not paired", BadgeTone.WARN)
        }

        serverInput.setText(prefs.getString(MeshPowerWorker.KEY_SERVER_URL, ""))
        nameInput.setText(pairedName ?: android.os.Build.MODEL)
        intent?.data?.let { deep ->
            deep.getQueryParameter("server")?.let { serverInput.setText(it) }
            deep.getQueryParameter("code")?.let { codeInput.setText(it) }
        }

        refreshPowerSummary()

        wifiSwitch.isChecked = wifiOnly
        wifiSwitch.setOnCheckedChangeListener { _, checked ->
            prefs.edit().putBoolean(MeshPowerWorker.KEY_WIFI_ONLY, checked).apply()
            NativeMeshBridge.init(prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20), checked)
            MeshPowerWorker.schedule(applicationContext, checked)
            appendLog("Updated Wi-Fi-only bulk transfers: $checked")
        }

        val savedTree = prefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
        sharedFolderText.text = savedTree ?: "No shared folder selected"

        pickFolderButton.setOnClickListener { pickFolderLauncher.launch(null) }

        toggleLogButton.setOnClickListener {
            logExpanded = !logExpanded
            logOutput.visibility = if (logExpanded) View.VISIBLE else View.GONE
            clearLogButton.visibility = if (logExpanded) View.VISIBLE else View.GONE
            toggleLogButton.text = if (logExpanded) "Hide Log" else "Show Log"
        }

        clearLogButton.setOnClickListener {
            logs.clear()
            logOutput.text = "No log entries yet."
        }

        testButton.setOnClickListener {
            val srv = serverInput.text?.toString()?.trim()?.trimEnd('/') ?: ""
            if (srv.isEmpty()) {
                setBadge("Missing URL", BadgeTone.ERR)
                statusBanner.text = "Please enter the Server URL first."
                appendLog("Connection test aborted: Server URL is empty.")
                return@setOnClickListener
            }
            lifecycleScope.launch {
                setBusy(true, "Testing connection to $srv/up ...")
                appendLog("GET $srv/up ...")
                val probe = withContext(Dispatchers.IO) { probeServerHealth(srv) }
                setBusy(false)
                if (probe.ok) {
                    setBadge(if (pairedToken != null) "Online" else "Reachable", BadgeTone.OK)
                    statusBanner.text = "Server reachable (HTTP ${probe.statusCode}) in ${probe.elapsedMs} ms."
                    appendLog("OK HTTP ${probe.statusCode} in ${probe.elapsedMs} ms")
                } else {
                    setBadge("Unreachable", BadgeTone.ERR)
                    statusBanner.text = "Connection failed: ${probe.message}"
                    appendLog("FAILED (${probe.elapsedMs} ms): ${probe.message}")
                    if (!logExpanded) {
                        logExpanded = true
                        logOutput.visibility = View.VISIBLE
                        clearLogButton.visibility = View.VISIBLE
                        toggleLogButton.text = "Hide Log"
                    }
                }
            }
        }

        pairButton.setOnClickListener {
            val srv = serverInput.text?.toString()?.trim()?.trimEnd('/') ?: ""
            val code = codeInput.text?.toString()?.trim() ?: ""
            val devName = nameInput.text?.toString()?.trim().orEmpty().ifEmpty { android.os.Build.MODEL }
            if (srv.isEmpty() || code.isEmpty()) {
                setBadge("Missing fields", BadgeTone.ERR)
                statusBanner.text = "Enter both Server URL and Pairing Code."
                return@setOnClickListener
            }
            lifecycleScope.launch {
                setBusy(true, "Pairing device with $srv ...")
                appendLog("POST $srv/api/v1/mesh/pair (device=$devName)")
                val res = withContext(Dispatchers.IO) { NativeMeshBridge.pair(srv, code, devName) }
                setBusy(false)
                if (res.ok && res.authToken != null) {
                    prefs.edit()
                        .putString(MeshPowerWorker.KEY_SERVER_URL, srv)
                        .putString(MeshPowerWorker.KEY_AUTH_TOKEN, res.authToken)
                        .putString(MeshPowerWorker.KEY_DEVICE_NAME, res.deviceName ?: devName)
                        .apply()
                    MeshPowerWorker.schedule(applicationContext, wifiSwitch.isChecked)
                    setBadge("Paired", BadgeTone.OK)
                    statusBanner.text = "Paired device #${res.deviceId} (${res.deviceName})."
                    appendLog("Paired OK: device_id=${res.deviceId}")
                } else {
                    setBadge("Pair Failed", BadgeTone.ERR)
                    statusBanner.text = "Pair failed: ${res.error ?: "unknown error"}"
                    appendLog("Pair failed: ${res.error ?: "unknown error"}")
                }
            }
        }

        syncButton.setOnClickListener {
            val srv = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, "") ?: ""
            val tok = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, "") ?: ""
            if (srv.isEmpty() || tok.isEmpty()) {
                setBadge("Not paired", BadgeTone.WARN)
                statusBanner.text = "Pair this device first before syncing."
                return@setOnClickListener
            }
            lifecycleScope.launch {
                setBusy(true, "Running low-power sync cycle ...")
                val power = refreshPowerSummary()
                appendLog("Sync cycle (wifi=${power.onWifi}, battery=${power.batteryPercent}%, charging=${power.charging})")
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
                            syncedSummary = " · policies: ${policyManifest.policies.size}, indexed: $totalUpserted"
                            appendLog("Backup policies=${policyManifest.policies.size}, SAF entries indexed=$totalUpserted")
                        }
                    }
                }
                setBusy(false)
                if (res.ok) {
                    setBadge("Online", BadgeTone.OK)
                    statusBanner.text =
                        "Synced OK · active transfers: ${res.activeTransfers}$syncedSummary · next Doze window: ${res.dozeSleepSecs}s"
                    appendLog("Sync OK: active=${res.activeTransfers}, sleep=${res.dozeSleepSecs}s")
                } else {
                    setBadge("Sync Skipped", BadgeTone.WARN)
                    statusBanner.text = "Sync skipped/failed: ${res.error}"
                    appendLog("Sync skipped/failed: ${res.error}")
                }
                if (NativeMeshBridge.shouldHoldForeground(res.activeTransfers)) {
                    MeshTransferForegroundService.startForActiveTransfers(applicationContext)
                }
            }
        }
    }

    private fun refreshPowerSummary(): DevicePowerSnapshot {
        val power = DevicePowerReader.snapshot(applicationContext)
        val net = if (power.onWifi) "Unmetered Wi-Fi" else "Metered / Offline"
        val chg = if (power.charging) "charging" else "on battery"
        powerSummaryText.text = "Current state: $net · Battery ${power.batteryPercent}% ($chg)"
        return power
    }

    private fun setBusy(busy: Boolean, bannerMessage: String? = null) {
        busyIndicator.visibility = if (busy) View.VISIBLE else View.GONE
        testButton.isEnabled = !busy
        pairButton.isEnabled = !busy
        pickFolderButton.isEnabled = !busy
        syncButton.isEnabled = !busy
        if (bannerMessage != null) {
            statusBanner.text = bannerMessage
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
