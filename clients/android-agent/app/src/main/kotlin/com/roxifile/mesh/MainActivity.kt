package com.roxifile.mesh

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Minimal battery-first Kotlin shell for RoxiFile Storage Mesh:
 * handles pairing (manual or `roxifile://pair?...` deep link), Storage Access Framework
 * confined folder selection, Wi-Fi/battery floor configuration, and manual low-power sync.
 */
class MainActivity : AppCompatActivity() {

    private lateinit var serverInput: EditText
    private lateinit var codeInput: EditText
    private lateinit var nameInput: EditText
    private lateinit var statusText: TextView
    private lateinit var sharedFolderText: TextView

    private val pickFolderLauncher = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri: Uri? ->
        if (uri != null) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            contentResolver.takePersistableUriPermission(uri, flags)
            getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(MeshPowerWorker.KEY_SHARED_TREE_URI, uri.toString())
                .apply()
            sharedFolderText.text = "Shared SAF Root: $uri"
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val prefs = getSharedPreferences(MeshPowerWorker.PREFS_NAME, Context.MODE_PRIVATE)
        val minBattery = prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20)
        val wifiOnly = prefs.getBoolean(MeshPowerWorker.KEY_WIFI_ONLY, true)
        NativeMeshBridge.init(minBattery, wifiOnly)

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(40, 48, 40, 48)
        }

        statusText = TextView(this).apply {
            val existing = prefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, null)
            text = if (existing != null) "Paired as: $existing" else "Not paired yet"
            textSize = 15f
        }

        serverInput = EditText(this).apply {
            hint = "Server URL (e.g. https://files.example.com)"
            setText(prefs.getString(MeshPowerWorker.KEY_SERVER_URL, ""))
        }
        codeInput = EditText(this).apply {
            hint = "Pairing code (rxp_...)"
        }
        nameInput = EditText(this).apply {
            hint = "Phone label (e.g. Pixel 9)"
            setText(prefs.getString(MeshPowerWorker.KEY_DEVICE_NAME, android.os.Build.MODEL))
        }

        // Pre-fill from `roxifile://pair?server=...&code=...` deep links.
        intent?.data?.let { deep ->
            deep.getQueryParameter("server")?.let { serverInput.setText(it) }
            deep.getQueryParameter("code")?.let { codeInput.setText(it) }
        }

        val wifiSwitch = Switch(this).apply {
            text = "Transfer only on unmetered Wi-Fi (low battery impact)"
            isChecked = wifiOnly
            setOnCheckedChangeListener { _, checked ->
                prefs.edit().putBoolean(MeshPowerWorker.KEY_WIFI_ONLY, checked).apply()
                NativeMeshBridge.init(prefs.getInt(MeshPowerWorker.KEY_MIN_BATTERY, 20), checked)
                MeshPowerWorker.schedule(applicationContext, checked)
            }
        }

        sharedFolderText = TextView(this).apply {
            val saved = prefs.getString(MeshPowerWorker.KEY_SHARED_TREE_URI, null)
            text = if (saved != null) "Shared SAF Root: $saved" else "No shared folder chosen yet"
        }

        val pickButton = Button(this).apply {
            text = "Choose confined shared folder (SAF)"
            setOnClickListener { pickFolderLauncher.launch(null) }
        }

        val pairButton = Button(this).apply {
            text = "Pair device & schedule low-power sync"
            setOnClickListener {
                val srv = serverInput.text.toString().trim()
                val code = codeInput.text.toString().trim()
                val devName = nameInput.text.toString().trim().ifEmpty { android.os.Build.MODEL }
                lifecycleScope.launch {
                    val res = withContext(Dispatchers.IO) { NativeMeshBridge.pair(srv, code, devName) }
                    if (res.ok && res.authToken != null) {
                        prefs.edit()
                            .putString(MeshPowerWorker.KEY_SERVER_URL, srv)
                            .putString(MeshPowerWorker.KEY_AUTH_TOKEN, res.authToken)
                            .putString(MeshPowerWorker.KEY_DEVICE_NAME, res.deviceName ?: devName)
                            .apply()
                        MeshPowerWorker.schedule(applicationContext, wifiSwitch.isChecked)
                        statusText.text = "Paired device #${res.deviceId} (${res.deviceName})"
                    } else {
                        statusText.text = "Pair failed: ${res.error ?: "unknown error"}"
                    }
                }
            }
        }

        val syncButton = Button(this).apply {
            text = "Run one low-power sync cycle"
            setOnClickListener {
                val srv = prefs.getString(MeshPowerWorker.KEY_SERVER_URL, "") ?: ""
                val tok = prefs.getString(MeshPowerWorker.KEY_AUTH_TOKEN, "") ?: ""
                lifecycleScope.launch {
                    val power = DevicePowerReader.snapshot(applicationContext)
                    val res = withContext(Dispatchers.IO) { NativeMeshBridge.syncCycle(srv, tok, power) }
                    statusText.text = if (res.ok) {
                        "Synced OK · activeTransfers=${res.activeTransfers} · sleep=${res.dozeSleepSecs}s"
                    } else {
                        "Sync skipped/failed: ${res.error}"
                    }
                    if (NativeMeshBridge.shouldHoldForeground(res.activeTransfers)) {
                        MeshTransferForegroundService.startForActiveTransfers(applicationContext)
                    }
                }
            }
        }

        listOf(
            statusText,
            serverInput,
            codeInput,
            nameInput,
            pairButton,
            wifiSwitch,
            sharedFolderText,
            pickButton,
            syncButton,
        ).forEach { root.addView(it) }

        setContentView(ScrollView(this).apply { addView(root) })
    }
}
