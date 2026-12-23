package com.nyades.pulse.service

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color as AndroidColor
import android.graphics.Paint
import android.media.AudioManager
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.provider.Settings
import android.view.KeyEvent
import androidx.core.content.FileProvider
import com.nyades.pulse.NativeCore
import com.nyades.pulse.ble.BleHrClient
import com.nyades.pulse.ble.BleHrDevice
import com.nyades.pulse.ble.BleHrListener
import com.nyades.pulse.bridge.PcBridgeServer
import com.nyades.pulse.data.ApneaRow
import com.nyades.pulse.data.ArchivePointRow
import com.nyades.pulse.data.BloodPressureRow
import com.nyades.pulse.data.DailyTotalRow
import com.nyades.pulse.data.EcgRow
import com.nyades.pulse.data.EmotionRow
import com.nyades.pulse.data.HrvRow
import com.nyades.pulse.data.PulseConfig
import com.nyades.pulse.data.PulseDatabase
import com.nyades.pulse.data.PulseStore
import com.nyades.pulse.data.SkinTempRow
import com.nyades.pulse.data.SleepSessionRow
import com.nyades.pulse.data.StressRow
import com.nyades.pulse.data.TouchZoneConfig
import com.nyades.pulse.data.WorkoutRow
import com.nyades.pulse.health.HealthConnectManager
import com.nyades.pulse.health.HealthConnectStatus
import com.nyades.pulse.studio.StudioDesign
import com.nyades.pulse.watch.BondedWatch
import com.nyades.pulse.watch.HuaweiWatchClient
import com.nyades.pulse.watch.InstalledFaceModel
import com.nyades.pulse.watch.WatchAlarmModel
import com.nyades.pulse.watch.WatchAppModel
import com.nyades.pulse.watch.WatchListener
import com.nyades.pulse.watch.WatchSongModel
import java.io.File
import java.io.FileOutputStream
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import com.nyades.pulse.weather.WeatherFetcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

data class PulseUiState(
    val rustVersion: String = "",
    val config: PulseConfig = PulseConfig(),
    val bondedWatches: List<BondedWatch> = emptyList(),
    val bleDevices: List<BleHrDevice> = emptyList(),
    val watchConnected: Boolean = false,
    val watchConnecting: Boolean = false,
    val watchHasSavedToken: Boolean = false,
    val watchStage: Int = 0, // 0=idle, 1=BT, 2=ID, 3=RFCOMM, 4=Confirm, 5=Sync/Ready
    val watchStageDetail: String = "",
    val watchStageFailed: Boolean = false,
    val watchWaitingConfirm: Boolean = false,
    val watchConfirmSeconds: Int = 0,
    val watchStatus: String = "Disconnected",
    val watchModel: String = "",
    val watchFirmware: String = "",
    val bleConnected: Boolean = false,
    val bleStatus: String = "Idle",
    val bridgeRunning: Boolean = false,
    val bridgeClientIp: String? = null,
    val bridgePausedByPhone: Boolean = false,
    val bridgeStatus: String = "Off",
    val localIp: String = "127.0.0.1",
    val batteryOptimized: Boolean = false,
    // Live Telemetry
    val hrLive: Boolean = false,
    val bpm: Int = 0,
    val avgBpm: Int = 0,
    val minBpm: Int = 0,
    val maxBpm: Int = 0,
    val baselineBpm: Int = 0,
    val heartSpike: Float = 0f,
    val heartSpikeActive: Boolean = false,
    val hrvMs: Float? = null,
    val hrZone: String = "Idle",
    val hrHistory: List<Int> = emptyList(),
    val offWrist: Boolean = false,
    val battery: Int? = null,
    val charging: Boolean = false,
    val steps: Int? = null,
    val calories: Int? = null,
    val distanceM: Int? = null,
    val spo2: Int? = null,
    val rhr: Int? = null,
    val totalSavedSamples: Int = 0,
    // Full Health Suite (24h Archive, TruSleep, Blood Pressure, Stress, Skin Temp, Workouts)
    val archivePoints: List<ArchivePointRow> = emptyList(),
    val sleepSessions: List<SleepSessionRow> = emptyList(),
    val bloodPressures: List<BloodPressureRow> = emptyList(),
    val stressRecords: List<StressRow> = emptyList(),
    val skinTemps: List<SkinTempRow> = emptyList(),
    val workouts: List<WorkoutRow> = emptyList(),
    val ecgRecords: List<EcgRow> = emptyList(),
    val hrvRecords: List<HrvRow> = emptyList(),
    val emotionRecords: List<EmotionRow> = emptyList(),
    val apneaRecords: List<ApneaRow> = emptyList(),
    val dailyTotals: List<DailyTotalRow> = emptyList(),
    val watchSyncing: Boolean = false,
    // Google Fit / Android Health Connect
    val healthConnect: HealthConnectStatus = HealthConnectStatus(),
    val healthSyncing: Boolean = false,
    // VRChat OSC & Touch
    val oscPacketsSent: Long = 0L,
    val oscChatboxPreview: String = "",
    val oscError: String? = null,
    val lastTouchEvent: String = "",
    // Watch Extras & Pro Suite (Music, Apps, Quick Replies, Camera Shutter)
    val alarms: List<WatchAlarmModel> = emptyList(),
    val faces: List<InstalledFaceModel> = emptyList(),
    val watchMusicFreeMb: Int = 0,
    val watchSongs: List<WatchSongModel> = emptyList(),
    val watchAppOsInfo: String = "",
    val watchApps: List<WatchAppModel> = emptyList(),
    val cameraShutterActive: Boolean = false,
    val studioDesign: StudioDesign = StudioDesign(),
    val transferLabel: String = "",
    val transferPct: Int = 0,
    val lastWeather: String = "",
    val nowPlaying: String = "",
    val lastNotice: String = "",
)

object PulseController : WatchListener, BleHrListener {
    private var appContext: Context? = null
    private lateinit var store: PulseStore
    private lateinit var db: PulseDatabase
    private lateinit var watchClient: HuaweiWatchClient
    private lateinit var bleClient: BleHrClient
    private lateinit var bridgeServer: PcBridgeServer

    private val ioPool = Executors.newCachedThreadPool()
    private val hcScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val initialized = AtomicBoolean(false)
    private val tickerRunning = AtomicBoolean(false)
    private val userDisconnected = AtomicBoolean(false)
    private val bridgeGen = java.util.concurrent.atomic.AtomicLong(0L)
    private var beatPhase = false
    private var lastDbSaveMs = 0L
    private var lastAutoReconnectMs = 0L
    private var lastKeepaliveMs = 0L
    private var autoReconnectAttempts = 0
    private var wasWatchConnectedBeforeBridge = false

    private val _state = MutableStateFlow(PulseUiState())
    val state: StateFlow<PulseUiState> = _state.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (initialized.getAndSet(true)) return
        val ctx = context.applicationContext
        appContext = ctx
        store = PulseStore(ctx)
        db = PulseDatabase(ctx)
        watchClient = HuaweiWatchClient(ctx, store, this)
        bleClient = BleHrClient(ctx, this)
        bridgeServer = PcBridgeServer(
            context = ctx,
            getPin = { _state.value.config.bridgePin },
            getPort = { _state.value.config.bridgePort },
            getMode = { _state.value.config.deviceMode },
            getWatchMac = { _state.value.config.watchMac },
            getWatchName = {
                val c = _state.value.config
                if (c.deviceMode == "ble") c.bleName else c.watchName
            },
            getSessionCred = {
                val mac = _state.value.config.watchMac.trim().uppercase()
                val tok = if (mac.isNotEmpty()) store.getHiChainToken(mac) else ByteArray(0)
                if (tok.isNotEmpty()) {
                    Pair(store.getOrCreateDeviceId(), NativeCore.bytesToHex(tok).lowercase())
                } else {
                    null
                }
            },
            onAcquireRfcomm = {
                ensureForegroundService()
                bridgeGen.incrementAndGet()
                val activeOrConnecting = watchClient.isConnected() || watchClient.isConnecting()
                if (activeOrConnecting) {
                    wasWatchConnectedBeforeBridge = true
                    watchClient.releaseForBridge()
                    val deadline = System.currentTimeMillis() + 1800L
                    while (watchClient.isConnecting() && System.currentTimeMillis() < deadline) {
                        Thread.sleep(50L)
                    }
                }
            },
            onReleaseRfcomm = {
                val myGen = bridgeGen.get()
                watchClient.clearBridgePause()
                if (wasWatchConnectedBeforeBridge) {
                    ioPool.execute {
                        // Wait 4.5s so Windows PC reconnects never collide with Android standalone auto-resume
                        Thread.sleep(4500L)
                        if (bridgeGen.get() == myGen && _state.value.bridgeClientIp == null) {
                            wasWatchConnectedBeforeBridge = false
                            val cfg = _state.value.config
                            if (cfg.watchMac.isNotBlank() && !watchClient.isConnected() && !watchClient.isConnecting()) {
                                watchClient.connect(cfg.watchMac, cfg.huaweiId, false, cfg.liveHrEnabled, cfg.liveHrActiveRri)
                                _state.update { it.copy(watchConnecting = watchClient.isConnecting()) }
                            }
                        }
                    }
                }
            },
            onBridgeState = { running, clientIp, status ->
                _state.update {
                    it.copy(
                        bridgeRunning = running,
                        bridgeClientIp = clientIp,
                        bridgePausedByPhone = bridgeServer.isYieldedToPhone(),
                        bridgeStatus = status,
                        localIp = bridgeServer.getLocalWifiIp(),
                    )
                }
                notifyForegroundService()
            },
        )

        val cfg = store.load()
        val rustVer = runCatching { NativeCore.nativeVersion() }.getOrDefault("rust-core-unavailable")
        _state.update {
            it.copy(
                rustVersion = rustVer,
                config = cfg,
                watchHasSavedToken = cfg.watchMac.isNotBlank() && store.hasHiChainToken(cfg.watchMac),
                localIp = bridgeServer.getLocalWifiIp(),
                totalSavedSamples = runCatching { db.totalCount() }.getOrDefault(0),
            )
        }
        refreshBondedWatches()
        reloadHealthCacheFromDb()
        refreshHealthConnectStatus()
        refreshBatteryOptimizationState()
        registerBluetoothReceiver(ctx)
        if (cfg.bridgeEnabled) {
            bridgeServer.start()
            ensureForegroundService()
        }
        // If Phone was the active Watch owner before an update/restart, ensure foreground service & auto-reconnect!
        if (cfg.watchAutoConnect && cfg.deviceMode == "huawei" && cfg.watchMac.isNotBlank() && store.hasHiChainToken(cfg.watchMac)) {
            ensureForegroundService()
        }
        startTicker()
    }

    fun refreshBatteryOptimizationState() {
        val ctx = appContext ?: return
        val pm = ctx.getSystemService(Context.POWER_SERVICE) as? PowerManager
        val ignoring = pm?.isIgnoringBatteryOptimizations(ctx.packageName) ?: true
        _state.update { it.copy(batteryOptimized = !ignoring) }
    }

    fun requestIgnoreBatteryOptimizations() {
        val ctx = appContext ?: return
        runCatching {
            val intent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                data = Uri.parse("package:${ctx.packageName}")
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            ctx.startActivity(intent)
        }.onFailure {
            runCatching {
                ctx.startActivity(
                    Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
        }
    }

    private fun registerBluetoothReceiver(ctx: Context) {
        val filter = IntentFilter().apply {
            addAction(BluetoothDevice.ACTION_ACL_CONNECTED)
            addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
        }
        val rx = object : BroadcastReceiver() {
            override fun onReceive(c: Context?, intent: Intent?) {
                val act = intent?.action ?: return
                if (act == BluetoothAdapter.ACTION_STATE_CHANGED) {
                    val st = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)
                    if (st == BluetoothAdapter.STATE_ON) {
                        autoReconnectAttempts = 0
                        lastAutoReconnectMs = 0L
                    }
                } else if (act == BluetoothDevice.ACTION_ACL_CONNECTED) {
                    val dev = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE, BluetoothDevice::class.java)
                    } else {
                        @Suppress("DEPRECATION")
                        intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE)
                    }
                    val mac = _state.value.config.watchMac.trim()
                    if (dev != null && mac.isNotBlank() && dev.address.equals(mac, ignoreCase = true)) {
                        // Watch just came back into BT range -> speed up auto-reconnect if phone owns watch
                        autoReconnectAttempts = 0
                        lastAutoReconnectMs = 0L
                    }
                }
            }
        }
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                ctx.registerReceiver(rx, filter, Context.RECEIVER_EXPORTED)
            } else {
                ctx.registerReceiver(rx, filter)
            }
        }
    }

    fun reloadHealthCacheFromDb() {
        ioPool.execute {
            runCatching {
                val archive = db.recentArchivePoints(hoursBack = 24)
                val sleeps = db.recentSleepSessions(30)
                val bps = db.recentBloodPressure(60)
                val stress = db.recentStressRecords(hoursBack = 48)
                val temps = db.recentSkinTemp(60)
                val workouts = db.recentWorkouts(30)
                val ecgs = db.recentEcgRecords(20)
                val hrvs = db.recentHrvRecords(80)
                val emos = db.recentEmotionRecords(40)
                val apneas = db.recentApneaRecords(20)
                val totals = db.recentDailyTotals(14)
                val latestSpo2 = archive.lastOrNull { it.spo2 != null }?.spo2
                val latestRhr = archive.lastOrNull { it.restHr != null }?.restHr
                val today = totals.firstOrNull()
                _state.update { s ->
                    s.copy(
                        archivePoints = archive,
                        sleepSessions = sleeps,
                        bloodPressures = bps,
                        stressRecords = stress,
                        skinTemps = temps,
                        workouts = workouts,
                        ecgRecords = ecgs,
                        hrvRecords = hrvs,
                        emotionRecords = emos,
                        apneaRecords = apneas,
                        dailyTotals = totals,
                        spo2 = s.spo2 ?: latestSpo2,
                        rhr = s.rhr ?: latestRhr,
                        steps = s.steps ?: today?.steps,
                        calories = s.calories ?: today?.calories,
                        distanceM = s.distanceM ?: today?.distanceM,
                        totalSavedSamples = db.totalCount(),
                    )
                }
            }
        }
    }

    fun refreshHealthConnectStatus() {
        val ctx = appContext ?: return
        hcScope.launch {
            val status = HealthConnectManager.checkStatus(ctx)
            _state.update { it.copy(healthConnect = status) }
        }
    }

    fun syncToHealthConnect(silent: Boolean = false) {
        val ctx = appContext ?: return
        if (_state.value.healthSyncing) return
        _state.update { it.copy(healthSyncing = true) }
        hcScope.launch {
            try {
                val res = HealthConnectManager.syncAll(ctx, db, _state.value.watchModel)
                val status = HealthConnectManager.checkStatus(ctx)
                if (res.ok) {
                    val now = System.currentTimeMillis()
                    updateConfig { it.copy(lastHcSyncMs = now, lastHcSyncSummary = res.summary) }
                    if (res.importedBpCount > 0) reloadHealthCacheFromDb()
                }
                _state.update { it.copy(healthConnect = status, healthSyncing = false) }
                if (!silent || !res.ok) {
                    postNotice(res.summary)
                }
            } catch (e: Exception) {
                _state.update { it.copy(healthSyncing = false) }
                postNotice("Google Fit sync error: ${e.message}")
            }
        }
    }

    fun logBloodPressure(
        systolic: Int,
        diastolic: Int,
        pulse: Int?,
        posture: String,
        location: String,
        irregular: Boolean,
        note: String,
    ) {
        if (systolic !in 50..260 || diastolic !in 30..180 || systolic <= diastolic) {
            postNotice("Enter valid SYS / DIA values (e.g. 120 / 80)")
            return
        }
        ioPool.execute {
            val row = BloodPressureRow(
                tsMs = System.currentTimeMillis(),
                systolic = systolic,
                diastolic = diastolic,
                pulse = pulse?.takeIf { it in 30..230 },
                posture = posture,
                location = location,
                irregularPulse = irregular,
                note = note.trim(),
                source = "manual",
            )
            db.upsertBloodPressure(row)
            reloadHealthCacheFromDb()
            postNotice("Saved BP: $systolic/$diastolic mmHg")
            if (_state.value.config.healthConnectAutoSync && _state.value.healthConnect.grantedCount > 0) {
                syncToHealthConnect(silent = true)
            }
        }
    }

    fun deleteBloodPressure(tsMs: Long) {
        ioPool.execute {
            db.deleteBloodPressure(tsMs)
            reloadHealthCacheFromDb()
        }
    }

    fun openGoogleFit() {
        val ctx = appContext ?: return
        HealthConnectManager.openGoogleFit(ctx)
    }

    fun openHealthConnectSettings() {
        val ctx = appContext ?: return
        HealthConnectManager.openHealthConnectSettings(ctx)
    }

    fun toggleWatchAutoHr(enabled: Boolean) {
        updateConfig { it.copy(watchAutoHr = enabled) }
        ioPool.execute {
            runCatching { watchClient.setWatchAutoHr(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun toggleWatchTruSleep(enabled: Boolean) {
        updateConfig { it.copy(watchTruSleep = enabled) }
        ioPool.execute {
            runCatching { watchClient.setWatchTruSleep(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun toggleWatchAutoSpo2(enabled: Boolean) {
        updateConfig { it.copy(watchAutoSpo2 = enabled) }
        ioPool.execute {
            runCatching { watchClient.setWatchAutoSpo2(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun toggleWatchAutoSkinTemp(enabled: Boolean) {
        updateConfig { it.copy(watchAutoSkinTemp = enabled) }
        ioPool.execute {
            runCatching { watchClient.setWatchAutoSkinTemp(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun toggleWatchAutoStress(enabled: Boolean) {
        updateConfig { it.copy(watchAutoStress = enabled) }
        ioPool.execute {
            runCatching { watchClient.setWatchAutoStress(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun setWatchHighHrAlert(enabled: Boolean, bpm: Int = _state.value.config.watchHighHrBpm) {
        val clamped = bpm.coerceIn(100, 180)
        updateConfig { it.copy(watchHighHrAlert = enabled, watchHighHrBpm = clamped) }
        ioPool.execute {
            runCatching { watchClient.setWatchHighHrAlert(enabled, clamped) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun setWatchLowHrAlert(enabled: Boolean, bpm: Int = _state.value.config.watchLowHrBpm) {
        val clamped = bpm.coerceIn(40, 70)
        updateConfig { it.copy(watchLowHrAlert = enabled, watchLowHrBpm = clamped) }
        ioPool.execute {
            runCatching { watchClient.setWatchLowHrAlert(enabled, clamped) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun setWatchLowSpo2Alert(enabled: Boolean, pct: Int = _state.value.config.watchLowSpo2Pct) {
        val clamped = pct.coerceIn(75, 95)
        updateConfig { it.copy(watchLowSpo2Alert = enabled, watchLowSpo2Pct = clamped) }
        ioPool.execute {
            runCatching { watchClient.setWatchLowSpo2Alert(enabled, clamped) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun saveWatchStepGoal(goal: Int = _state.value.config.watchStepGoal) {
        val clamped = goal.coerceIn(1000, 50000)
        updateConfig { it.copy(watchStepGoal = clamped) }
        ioPool.execute {
            runCatching { watchClient.setWatchStepGoal(clamped) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun applyUserProfile() {
        val cfg = _state.value.config
        ioPool.execute {
            runCatching {
                watchClient.applyUserProfile(cfg.watchHeightCm, cfg.watchWeightKg, cfg.watchAge, cfg.watchMale)
            }.onFailure { postNotice(it.message ?: "Connect Watch D3 first") }
        }
    }

    fun applyWatchLanguage() {
        val cfg = _state.value.config
        val locale = if (cfg.language == "ru") "ru-RU" else "en-US"
        ioPool.execute {
            runCatching { watchClient.applyWatchLanguage(locale, cfg.watchImperial) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 first") }
        }
    }

    // ── Watch D3 Pro Controls: Raise-to-Wake, DND, Camera Shutter, Quick Replies ──

    fun toggleWatchRaiseToWake(enabled: Boolean) {
        updateConfig { it.copy(watchRaiseToWake = enabled) }
        ioPool.execute {
            runCatching { watchClient.setRaiseToWake(enabled) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun applyWatchDnd(
        enabled: Boolean = _state.value.config.watchDndEnabled,
        startHour: Int = _state.value.config.watchDndStartHour,
        startMin: Int = _state.value.config.watchDndStartMin,
        endHour: Int = _state.value.config.watchDndEndHour,
        endMin: Int = _state.value.config.watchDndEndMin,
    ) {
        val sh = startHour.coerceIn(0, 23)
        val sm = startMin.coerceIn(0, 59)
        val eh = endHour.coerceIn(0, 23)
        val em = endMin.coerceIn(0, 59)
        updateConfig {
            it.copy(
                watchDndEnabled = enabled,
                watchDndStartHour = sh,
                watchDndStartMin = sm,
                watchDndEndHour = eh,
                watchDndEndMin = em,
            )
        }
        ioPool.execute {
            runCatching { watchClient.setDndSchedule(enabled, sh, sm, eh, em, 0x7F) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun toggleWatchCameraRemote(enabled: Boolean) {
        updateConfig { it.copy(watchCameraRemote = enabled) }
        _state.update { it.copy(cameraShutterActive = enabled) }
        ioPool.execute {
            runCatching { watchClient.setCameraRemote(if (enabled) 0 else 2) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun queryWatchQuickReplies() {
        ioPool.execute {
            runCatching { watchClient.queryQuickReplies() }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    fun saveWatchQuickReplies(replies: List<String>) {
        val clean = replies.map { it.trim() }.filter { it.isNotEmpty() }.take(10)
        if (clean.isEmpty()) return
        updateConfig { it.copy(watchQuickReplies = clean) }
        ioPool.execute {
            runCatching { watchClient.updateQuickReplies(clean) }
                .onFailure { postNotice(it.message ?: "Connect Watch D3 on Phone first") }
        }
    }

    // ── Watch D3 Music, Apps & Custom .hwt Watch Face Installer ──

    private fun readUriBytesAndName(uri: Uri, fallbackName: String): Pair<String, ByteArray>? {
        val ctx = appContext ?: return null
        val name = runCatching {
            ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull()?.takeIf { it.isNotBlank() } ?: fallbackName
        val bytes = runCatching {
            ctx.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        }.getOrNull() ?: return null
        return name to bytes
    }

    fun refreshWatchMusic() = ioPool.execute { runCatching { watchClient.refreshMusic() } }

    fun uploadWatchMusicFromUri(uri: Uri) {
        ioPool.execute {
            runCatching {
                val (fname, bytes) = readUriBytesAndName(uri, "track.mp3")
                    ?: throw IllegalStateException("Could not read audio file")
                val stem = fname.substringBeforeLast('.').ifBlank { "Track" }
                watchClient.uploadMusicMp3(fname, stem, "Nyades Pulse", bytes)
            }.onFailure {
                _state.update { s -> s.copy(transferLabel = "", transferPct = 0) }
                postNotice("Music upload failed: ${it.message}")
            }
        }
    }

    fun deleteWatchMusic(songId: Int) {
        ioPool.execute {
            runCatching { watchClient.deleteMusic(songId) }
                .onFailure { postNotice("Delete track failed: ${it.message}") }
        }
    }

    fun refreshWatchApps() = ioPool.execute { runCatching { watchClient.refreshApps() } }

    fun installWatchHapFromUri(uri: Uri) {
        ioPool.execute {
            runCatching {
                val (fname, bytes) = readUriBytesAndName(uri, "app.hap")
                    ?: throw IllegalStateException("Could not read .hap package")
                watchClient.installHapApp(fname, bytes)
            }.onFailure {
                _state.update { s -> s.copy(transferLabel = "", transferPct = 0) }
                postNotice("App install failed: ${it.message}")
            }
        }
    }

    fun uninstallWatchApp(pkg: String) {
        ioPool.execute {
            runCatching { watchClient.uninstallApp(pkg) }
                .onFailure { postNotice("Uninstall failed: ${it.message}") }
        }
    }

    fun installHwtFaceFromUri(uri: Uri, replaceSlot: Boolean) {
        ioPool.execute {
            runCatching {
                val (_, bytes) = readUriBytesAndName(uri, "watchface.hwt")
                    ?: throw IllegalStateException("Could not read .hwt file")
                watchClient.installHwtFace(bytes, _state.value.faces, replaceSlot)
            }.onFailure {
                _state.update { s -> s.copy(transferLabel = "", transferPct = 0) }
                postNotice(".hwt install failed: ${it.message}")
            }
        }
    }

    fun exportWorkoutGpxShareIntent(workout: WorkoutRow): Intent? {
        val ctx = appContext ?: return null
        if (workout.gpsPoints.isEmpty()) return null
        return runCatching {
            val arr = JSONArray()
            for (p in workout.gpsPoints) {
                arr.put(
                    JSONObject().apply {
                        put("ts_secs", p.tsSecs)
                        put("lat", p.lat)
                        put("lon", p.lon)
                        if (p.alt != null) put("alt", p.alt.toDouble()) else put("alt", JSONObject.NULL)
                        put("pause", p.pause)
                    },
                )
            }
            val title = HealthConnectManager.huaweiSportName(workout.sportType)
            val xml = NativeCore.nativeBuildGpxXml(title, arr.toString())
            val file = db.exportGpxFile(workout, title, xml)
            val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.fileprovider", file)
            Intent(Intent.ACTION_SEND).apply {
                type = "application/gpx+xml"
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_SUBJECT, "Nyades Pulse GPX · $title")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
        }.getOrNull()
    }

    fun exportEcgPngShareIntent(ecg: EcgRow): Intent? {
        val ctx = appContext ?: return null
        return runCatching {
            val w = 1600
            val h = 720
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val c = Canvas(bmp)
            c.drawColor(AndroidColor.rgb(12, 17, 29))

            // Medical ECG 25mm/s grid
            val minorGrid = Paint().apply { color = AndroidColor.argb(38, 251, 113, 133); strokeWidth = 1f }
            val majorGrid = Paint().apply { color = AndroidColor.argb(85, 251, 113, 133); strokeWidth = 2f }
            val top = 120f
            val bottom = h - 70f
            val left = 40f
            val right = w - 40f
            var x = left
            var i = 0
            while (x <= right) {
                c.drawLine(x, top, x, bottom, if (i % 5 == 0) majorGrid else minorGrid)
                x += 20f; i++
            }
            var y = top
            var j = 0
            while (y <= bottom) {
                c.drawLine(left, y, right, y, if (j % 5 == 0) majorGrid else minorGrid)
                y += 20f; j++
            }

            // Header text
            val titleP = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = AndroidColor.WHITE; textSize = 36f; isFakeBoldText = true
            }
            val subP = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = AndroidColor.rgb(186, 200, 224); textSize = 24f
            }
            val df = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault()).format(Date(ecg.startMs))
            c.drawText("Nyades Pulse · Watch D3 ECG Report", left, 54f, titleP)
            c.drawText("${ecg.arrhythmiaLabel}  ·  Avg ${ecg.avgHr} BPM  ·  ${ecg.durationSecs}s (${ecg.sampleRateHz} Hz)  ·  $df", left, 92f, subP)

            // Waveform trace
            if (ecg.samples.size >= 2) {
                val traceP = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    color = AndroidColor.rgb(52, 211, 153)
                    strokeWidth = 3.2f
                    style = Paint.Style.STROKE
                }
                val pts = ecg.samples.take(2500)
                val minV = pts.minOrNull() ?: -1f
                val maxV = pts.maxOrNull() ?: 1f
                val span = (maxV - minV).coerceAtLeast(0.2f)
                val stepX = (right - left) / (pts.size - 1).coerceAtLeast(1)
                val path = android.graphics.Path()
                pts.forEachIndexed { idx, v ->
                    val px = left + idx * stepX
                    val py = bottom - 20f - ((v - minV) / span) * (bottom - top - 40f)
                    if (idx == 0) path.moveTo(px, py) else path.lineTo(px, py)
                }
                c.drawPath(path, traceP)
            }
            c.drawText("Informational wellness recording — not a clinical diagnosis.", left, h - 22f, subP)

            val dir = File(ctx.cacheDir, "exports").apply { mkdirs() }
            val file = File(dir, "NyadesPulse_ECG_${ecg.startMs}.png")
            FileOutputStream(file).use { bmp.compress(Bitmap.CompressFormat.PNG, 95, it) }
            bmp.recycle()

            val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.fileprovider", file)
            Intent(Intent.ACTION_SEND).apply {
                type = "image/png"
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_SUBJECT, "Watch D3 ECG · ${ecg.arrhythmiaLabel} (${ecg.avgHr} BPM)")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
        }.getOrNull()
    }

    fun ensureForegroundService() {
        val ctx = appContext ?: return
        val intent = Intent(ctx, PulseForegroundService::class.java)
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                ctx.startForegroundService(intent)
            } else {
                ctx.startService(intent)
            }
        }
    }

    private fun notifyForegroundService() {
        val ctx = appContext ?: return
        PulseForegroundService.updateNotificationIfRunning(ctx, _state.value)
    }

    fun updateConfig(transform: (PulseConfig) -> PulseConfig) {
        val next = transform(_state.value.config)
        store.save(next)
        _state.update { it.copy(config = next) }
        if (next.bridgeEnabled && !bridgeServer.isRunning()) {
            bridgeServer.start()
        } else if (!next.bridgeEnabled && bridgeServer.isRunning()) {
            bridgeServer.stop()
        }
        if (!next.touchEnabled) {
            runCatching { NativeCore.nativeTouchStop() }
        }
    }

    fun regenerateBridgePin() {
        val newPin = store.generatePin()
        updateConfig { it.copy(bridgePin = newPin) }
        postNotice("Generated new Bridge PIN: $newPin")
    }

    fun refreshBondedWatches() {
        ioPool.execute {
            val list = watchClient.listBondedDevices()
            _state.update { s ->
                val cfg = s.config
                val nextCfg = if (cfg.watchMac.isBlank() && list.isNotEmpty()) {
                    val first = list.first()
                    val updated = cfg.copy(watchMac = first.address, watchName = first.name)
                    store.save(updated)
                    updated
                } else {
                    cfg
                }
                s.copy(bondedWatches = list, config = nextCfg, localIp = bridgeServer.getLocalWifiIp())
            }
        }
    }

    fun selectWatch(watch: BondedWatch) {
        updateConfig { it.copy(watchMac = watch.address, watchName = watch.name) }
        _state.update { it.copy(watchHasSavedToken = store.hasHiChainToken(watch.address)) }
    }

    fun connectWatch(forceRepair: Boolean = false) {
        ensureForegroundService()
        userDisconnected.set(false)
        autoReconnectAttempts = 0
        lastKeepaliveMs = System.currentTimeMillis()
        updateConfig { it.copy(watchAutoConnect = true) }
        val cfg = _state.value.config
        val needYieldBridge = bridgeServer.hasActiveClient() || _state.value.bridgeClientIp != null
        _state.update { it.copy(watchConnecting = true, watchStageFailed = false) }
        ioPool.execute {
            if (needYieldBridge) {
                // Cleanly yield Windows PC Bridge RFCOMM first so Watch D3 never returns "read failed"!
                bridgeServer.pauseForPhone(temporaryMs = 0L)
                _state.update { it.copy(bridgePausedByPhone = true) }
                postNotice("Paused PC Bridge — connecting Watch on Phone…")
                Thread.sleep(650L)
            }
            watchClient.connect(cfg.watchMac, cfg.huaweiId, forceRepair, cfg.liveHrEnabled, cfg.liveHrActiveRri)
            if (watchClient.isConnected()) {
                lastKeepaliveMs = System.currentTimeMillis()
                autoReconnectAttempts = 0
            }
            _state.update {
                it.copy(
                    watchConnecting = watchClient.isConnecting(),
                    watchHasSavedToken = cfg.watchMac.isNotBlank() && store.hasHiChainToken(cfg.watchMac),
                    bridgePausedByPhone = bridgeServer.isYieldedToPhone(),
                )
            }
        }
    }

    fun resumePcBridge() {
        userDisconnected.set(true)
        updateConfig { it.copy(watchAutoConnect = false) }
        ioPool.execute {
            if (watchClient.isConnected() || watchClient.isConnecting()) {
                watchClient.disconnect()
                Thread.sleep(350L)
            }
            bridgeServer.resumeFromPhone()
            _state.update { it.copy(bridgePausedByPhone = false, watchConnected = false) }
            postNotice("PC Bridge resumed — Windows PC can reconnect now")
            notifyForegroundService()
        }
    }

    fun cancelWatchConnect() {
        userDisconnected.set(true)
        updateConfig { it.copy(watchAutoConnect = false) }
        ioPool.execute {
            watchClient.cancelConnect()
            _state.update { it.copy(watchConnecting = false, watchWaitingConfirm = false, watchConfirmSeconds = 0) }
        }
    }

    fun disconnectWatch() {
        userDisconnected.set(true)
        updateConfig { it.copy(watchAutoConnect = false) }
        ioPool.execute {
            watchClient.disconnect()
            if (bridgeServer.isYieldedToPhone()) {
                bridgeServer.resumeFromPhone()
            }
            _state.update {
                it.copy(
                    watchConnected = false,
                    watchStatus = "Disconnected",
                    bridgePausedByPhone = false,
                )
            }
            notifyForegroundService()
        }
    }

    fun setLiveHr(enabled: Boolean, activeRri: Boolean = _state.value.config.liveHrActiveRri) {
        updateConfig { it.copy(liveHrEnabled = enabled, liveHrActiveRri = if (enabled) activeRri else false) }
        ioPool.execute {
            if (watchClient.isConnected()) {
                runCatching { watchClient.setLiveHr(enabled, activeRri) }
                    .onFailure { postNotice(it.message ?: "Live HR command failed") }
            } else {
                postNotice(if (enabled) "Saved — connect Watch on Phone to start Live HR" else "Saved — connect Watch on Phone to stop Live HR")
            }
        }
    }

    fun scanBle() {
        ensureForegroundService()
        bleClient.startScan()
    }

    fun connectBle(dev: BleHrDevice) {
        ensureForegroundService()
        updateConfig { it.copy(bleAddress = dev.address, bleName = dev.name) }
        bleClient.connect(dev.address)
    }

    fun disconnectBle() {
        bleClient.disconnect()
        _state.update { it.copy(bleConnected = false, bleStatus = "Disconnected") }
    }

    fun syncTime() = ioPool.execute { runCatching { watchClient.syncTime() }.onFailure { postNotice(it.message ?: "Error") } }
    fun syncHealth() {
        if (_state.value.watchSyncing) return
        _state.update { it.copy(watchSyncing = true) }
        ioPool.execute {
            val borrowedFromPc = !watchClient.isConnected() && (bridgeServer.hasActiveClient() || _state.value.bridgeClientIp != null)
            try {
                if (borrowedFromPc) {
                    val cfg = _state.value.config
                    if (cfg.watchMac.isBlank() || cfg.huaweiId.isBlank()) {
                        postNotice("Configure Watch & Huawei ID first")
                        return@execute
                    }
                    postNotice("Pausing PC Bridge briefly to sync Watch D3 health…")
                    bridgeServer.pauseForPhone(temporaryMs = 25_000L)
                    Thread.sleep(700L)
                    // connect() automatically runs syncHealth() at end of post-auth!
                    watchClient.connect(cfg.watchMac, cfg.huaweiId, false, false, false)
                    Thread.sleep(500L)
                    watchClient.disconnect()
                    bridgeServer.resumeFromPhone()
                } else {
                    watchClient.syncHealth()
                }
            } catch (e: Exception) {
                if (borrowedFromPc) bridgeServer.resumeFromPhone()
                postNotice(e.message ?: "Watch sync error")
            } finally {
                _state.update { it.copy(watchSyncing = false, bridgePausedByPhone = bridgeServer.isYieldedToPhone()) }
            }
        }
    }
    fun findWatch(start: Boolean) = ioPool.execute { runCatching { watchClient.findWatch(start) }.onFailure { postNotice(it.message ?: "Error") } }

    fun sendTestNotification() {
        ioPool.execute {
            runCatching {
                watchClient.sendNotification(
                    pkg = "com.nyades.pulse",
                    appName = "Nyades Pulse",
                    title = "Nyades Pulse Mobile",
                    text = "Watch D3 notification channel is active!",
                )
                postNotice("Test notification sent to Watch D3")
            }.onFailure { postNotice(it.message ?: "Not connected") }
        }
    }

    fun onAndroidNotificationPosted(pkg: String, appName: String, title: String, text: String, isMessenger: Boolean) {
        val cfg = _state.value.config
        if (!cfg.notifMirrorEnabled || !watchClient.isConnected()) return
        if (cfg.notifMessengersOnly && !isMessenger) return
        ioPool.execute {
            runCatching { watchClient.sendNotification(pkg, appName, title, text) }
        }
    }

    fun onMediaTrackChanged(artist: String, title: String, playing: Boolean) {
        val label = listOf(artist, title).filter { it.isNotBlank() }.joinToString(" - ")
        _state.update { it.copy(nowPlaying = if (playing) label else "") }
        if (_state.value.config.mediaRemoteEnabled && watchClient.isConnected()) {
            ioPool.execute {
                runCatching { watchClient.pushMusicInfo(artist, title, playing) }
            }
        }
    }

    fun fetchAndPushWeather() {
        val city = _state.value.config.weatherCity.trim().ifBlank { "Tokyo" }
        ioPool.execute {
            runCatching {
                val wx = WeatherFetcher.fetchOpenMeteo(city)
                val summary = "${wx.city} · ${wx.tempC}°C (${wx.lowC}°/${wx.highC}° · ${wx.humidity}%)"
                _state.update { it.copy(lastWeather = summary) }
                if (watchClient.isConnected()) {
                    watchClient.pushWeather(wx)
                } else {
                    postNotice("Fetched $summary (connect watch to push)")
                }
            }.onFailure { postNotice("Weather error: ${it.message}") }
        }
    }

    fun refreshAlarms() = ioPool.execute { runCatching { watchClient.refreshAlarms() } }

    fun addOrSaveAlarms(alarms: List<WatchAlarmModel>) {
        ioPool.execute {
            runCatching { watchClient.saveAlarms(alarms) }
                .onFailure { postNotice("Alarms error: ${it.message}") }
        }
    }

    fun refreshFaces() = ioPool.execute { runCatching { watchClient.refreshFaces() } }

    fun activateFace(face: InstalledFaceModel) {
        ioPool.execute {
            runCatching { watchClient.activateOrDeleteFace(face, delete = false) }
                .onFailure { postNotice(it.message ?: "Face error") }
        }
    }

    fun deleteFace(face: InstalledFaceModel) {
        ioPool.execute {
            runCatching { watchClient.activateOrDeleteFace(face, delete = true) }
                .onFailure { postNotice(it.message ?: "Face error") }
        }
    }

    fun updateStudioDesign(transform: (StudioDesign) -> StudioDesign) {
        _state.update { it.copy(studioDesign = transform(it.studioDesign)) }
    }

    fun pushStudioToWatch() {
        val design = _state.value.studioDesign
        ioPool.execute {
            runCatching {
                watchClient.pushStudioPhoto(design)
            }.onFailure {
                _state.update { s -> s.copy(transferLabel = "", transferPct = 0) }
                postNotice("Studio push failed: ${it.message}")
            }
        }
    }

    fun testTouchZone(zone: TouchZoneConfig) {
        ioPool.execute {
            runCatching {
                if (watchClient.isConnected()) {
                    watchClient.fireTouchHaptic(zone.label, zone.haptic)
                    _state.update { it.copy(lastTouchEvent = "Test · ${zone.label} (${zone.haptic})") }
                } else {
                    postNotice("Connect Watch D3 to test haptics")
                }
            }
        }
    }

    fun exportCsvShareIntent(): Intent? {
        val ctx = appContext ?: return null
        return runCatching {
            val csv = db.exportCsvFile()
            val uri: Uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.fileprovider", csv)
            Intent(Intent.ACTION_SEND).apply {
                type = "text/csv"
                putExtra(Intent.EXTRA_STREAM, uri)
                putExtra(Intent.EXTRA_SUBJECT, "Nyades Pulse Health Export")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
        }.getOrNull()
    }

    fun resetHrSession() {
        runCatching { NativeCore.nativeHrReset() }
        refreshHrFromNative()
    }

    fun postNotice(msg: String) {
        _state.update { it.copy(lastNotice = msg) }
    }

    private fun ingestHeartSample(bpm: Int, rrMs: List<Int>, source: String) {
        val snapStr = runCatching {
            NativeCore.nativeHrIngest(bpm, NativeCore.rrListToBeBytes(rrMs), 20)
        }.getOrNull() ?: return
        applyHrSnapshotJson(snapStr)
        val now = System.currentTimeMillis()
        if (bpm > 0 && now - lastDbSaveMs >= 5000L) {
            lastDbSaveMs = now
            val s = _state.value
            runCatching {
                db.insertSample(bpm, s.hrvMs, s.spo2, s.steps, s.battery, source)
                _state.update { it.copy(totalSavedSamples = db.totalCount()) }
            }
        }
        notifyForegroundService()
    }

    private fun refreshHrFromNative() {
        val snapStr = runCatching { NativeCore.nativeHrSnapshot() }.getOrNull() ?: return
        applyHrSnapshotJson(snapStr)
    }

    private fun applyHrSnapshotJson(snapStr: String) {
        if (snapStr.isEmpty()) return
        val j = runCatching { JSONObject(snapStr) }.getOrNull() ?: return
        val histArr = j.optJSONArray("history")
        val hist = if (histArr != null) List(histArr.length()) { histArr.getInt(it) } else emptyList()
        _state.update {
            it.copy(
                hrLive = j.optBoolean("live", false),
                bpm = j.optInt("bpm", 0),
                avgBpm = j.optInt("avg_bpm", 0),
                minBpm = j.optInt("min_bpm", 0),
                maxBpm = j.optInt("max_bpm", 0),
                baselineBpm = j.optInt("baseline_bpm", 0),
                heartSpike = j.optDouble("heart_spike", 0.0).toFloat(),
                heartSpikeActive = j.optBoolean("heart_spike_active", false),
                hrvMs = if (j.isNull("hrv_ms")) null else j.optDouble("hrv_ms").toFloat(),
                hrZone = j.optString("zone", "Idle"),
                hrHistory = hist,
            )
        }
    }

    private fun startTicker() {
        if (tickerRunning.getAndSet(true)) return
        Thread({
            while (tickerRunning.get()) {
                try {
                    Thread.sleep(250L)
                    tickOscAndTouch()
                    tickAutoReconnect()
                } catch (_: InterruptedException) {
                    break
                } catch (_: Exception) {
                }
            }
        }, "pulse-osc-touch-tick").apply {
            isDaemon = true
            start()
        }
    }

    private fun tickOscAndTouch() {
        val s = _state.value
        val cfg = s.config
        if (cfg.oscEnabled) {
            beatPhase = !beatPhase
            val inp = JSONObject().apply {
                put("host", cfg.oscHost)
                put("port", cfg.oscPort)
                put("pack_vrcosc", cfg.oscVrcosc)
                put("pack_nyades", cfg.oscNyades)
                put("pack_classic", cfg.oscClassic)
                put("pack_digits", cfg.oscDigits)
                put("chatbox", cfg.oscChatbox)
                put("chatbox_smart", cfg.oscChatboxSmart)
                put("chatbox_music", cfg.oscChatboxMusic)
                put("chatbox_tpl", cfg.oscChatboxTpl)
                put("chatbox_interval_ms", cfg.oscChatboxIntervalMs)
                put("connected", s.watchConnected || s.bleConnected)
                put("bpm", s.bpm)
                put("smoothed_bpm", s.bpm.toDouble())
                put("avg_bpm", s.avgBpm)
                put("baseline_bpm", s.baselineBpm)
                put("heart_spike", s.heartSpike.toDouble())
                put("heart_spike_active", s.heartSpikeActive)
                put("off_wrist", s.offWrist)
                put("spo2", s.spo2 ?: JSONObject.NULL)
                put("battery", s.battery ?: JSONObject.NULL)
                put("hrv_ms", s.hrvMs?.toDouble() ?: JSONObject.NULL)
                put("steps", s.steps ?: 0)
                put("beat_pulse", beatPhase)
                put("beat_toggle", beatPhase)
                put("now_playing", s.nowPlaying)
            }
            val out = runCatching { JSONObject(NativeCore.nativeOscTick(inp.toString())) }.getOrNull()
            if (out != null) {
                val sent = out.optInt("sent_packets", 0)
                val preview = out.optString("chatbox_preview", "")
                val err = if (out.isNull("error")) null else out.optString("error")
                _state.update {
                    it.copy(
                        oscPacketsSent = it.oscPacketsSent + sent,
                        oscChatboxPreview = preview,
                        oscError = err,
                    )
                }
            }
        }

        if (cfg.touchEnabled) {
            val zArr = JSONArray()
            for (z in cfg.touchZones) {
                zArr.put(
                    JSONObject().apply {
                        put("enabled", z.enabled)
                        put("address", z.address)
                        put("haptic", z.haptic)
                    },
                )
            }
            val tCfg = JSONObject().apply {
                put("port", cfg.touchPort)
                put("threshold_pct", cfg.touchThresholdPct)
                put("cooldown_ms", cfg.touchCooldownMs)
                put("zones", zArr)
            }
            val evStr = runCatching { NativeCore.nativeTouchPoll(tCfg.toString()) }.getOrDefault("")
            if (evStr.isNotEmpty()) {
                val ev = runCatching { JSONObject(evStr) }.getOrNull()
                if (ev != null && ev.has("label")) {
                    val label = ev.optString("label", "Touch")
                    val haptic = ev.optString("haptic", "tap")
                    _state.update { it.copy(lastTouchEvent = "$label · $haptic") }
                    if (watchClient.isConnected()) {
                        ioPool.execute { runCatching { watchClient.fireTouchHaptic(label, haptic) } }
                    }
                }
            }
        }
    }

    private fun tickAutoReconnect() {
        val now = System.currentTimeMillis()
        val s = _state.value
        val cfg = s.config
        if (cfg.deviceMode != "huawei") return

        // 1. While connected on Phone, send a lightweight 45s keepalive (01/08 battery + 07/03 totals)
        //    so Watch D3 never closes an idle LinkLayer RFCOMM socket when Live HR is OFF.
        if (s.watchConnected && !s.watchSyncing) {
            if (lastKeepaliveMs == 0L) lastKeepaliveMs = now
            if (now - lastKeepaliveMs >= 45_000L) {
                lastKeepaliveMs = now
                ioPool.execute {
                    if (watchClient.isConnected() && !_state.value.watchSyncing) {
                        val alive = watchClient.keepalivePing()
                        if (!alive) {
                            autoReconnectAttempts = 0
                            lastAutoReconnectMs = 0L
                        }
                    }
                }
            }
            return
        }

        // 2. Auto-reconnect whenever the user wants Phone Watch link active (watchAutoConnect == true),
        //    even after RFCOMM drops (which reset watchStage=0) or app restarts/updates!
        if (userDisconnected.get()) return
        if (!cfg.watchAutoConnect && !s.bridgePausedByPhone) return
        if (s.watchConnecting || s.watchSyncing) return
        if (s.bridgeClientIp != null || bridgeServer.hasActiveClient()) return
        if (watchClient.isPausedForBridge()) return
        if (!s.watchHasSavedToken || cfg.watchMac.isBlank() || cfg.huaweiId.length !in 6..32) return

        val backoffMs = when (autoReconnectAttempts) {
            0 -> 3_000L
            1 -> 6_000L
            2 -> 12_000L
            3 -> 20_000L
            else -> 35_000L
        }
        if (now - lastAutoReconnectMs < backoffMs) return
        val btOn = runCatching {
            val mgr = appContext?.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
            mgr?.adapter?.isEnabled == true
        }.getOrDefault(false)
        if (!btOn) return

        lastAutoReconnectMs = now
        autoReconnectAttempts = (autoReconnectAttempts + 1).coerceAtMost(10)
        ioPool.execute {
            if (!userDisconnected.get() && !watchClient.isConnected() && !watchClient.isConnecting() && !bridgeServer.hasActiveClient()) {
                _state.update { it.copy(watchConnecting = true, watchStageFailed = false) }
                watchClient.connect(cfg.watchMac, cfg.huaweiId, false, cfg.liveHrEnabled, cfg.liveHrActiveRri)
                if (watchClient.isConnected()) {
                    autoReconnectAttempts = 0
                    lastKeepaliveMs = System.currentTimeMillis()
                }
                _state.update { it.copy(watchConnecting = watchClient.isConnecting()) }
            }
        }
    }

    // ── WatchListener callbacks ──

    override fun onWatchStatus(connected: Boolean, status: String, model: String, firmware: String) {
        _state.update {
            it.copy(
                watchConnected = connected,
                watchConnecting = if (connected) false else watchClient.isConnecting(),
                watchHasSavedToken = it.config.watchMac.isNotBlank() && store.hasHiChainToken(it.config.watchMac),
                watchStatus = status,
                watchModel = if (model.isNotBlank()) model else it.watchModel,
                watchFirmware = if (firmware.isNotBlank()) firmware else it.watchFirmware,
            )
        }
        notifyForegroundService()
    }

    override fun onWatchStage(
        stage: Int,
        detail: String,
        waitingConfirm: Boolean,
        confirmSecondsLeft: Int,
        failed: Boolean,
    ) {
        _state.update {
            it.copy(
                watchStage = stage,
                watchStageDetail = detail,
                watchWaitingConfirm = waitingConfirm,
                watchConfirmSeconds = confirmSecondsLeft,
                watchStageFailed = failed,
                watchConnecting = watchClient.isConnecting(),
            )
        }
    }

    override fun onWatchTelemetry(
        bpm: Int?,
        rrMs: List<Int>,
        battery: Int?,
        steps: Int?,
        calories: Int?,
        distanceM: Int?,
        spo2: Int?,
        rhr: Int?,
        charging: Boolean?,
    ) {
        if (bpm != null || rrMs.isNotEmpty()) {
            ingestHeartSample(bpm ?: 0, rrMs, "watch_d3")
        }
        _state.update {
            val nextSteps = steps ?: it.steps
            val nextCal = calories ?: it.calories
            val nextDist = distanceM ?: it.distanceM
            it.copy(
                battery = battery ?: it.battery,
                steps = nextSteps,
                calories = nextCal,
                distanceM = nextDist,
                spo2 = spo2 ?: it.spo2,
                rhr = rhr ?: it.rhr,
                charging = charging ?: it.charging,
                offWrist = false,
            )
        }
        if (steps != null || calories != null || distanceM != null) {
            val cur = _state.value
            ioPool.execute {
                runCatching {
                    db.upsertDailyTotal(cur.steps ?: 0, cur.calories ?: 0, cur.distanceM ?: 0)
                }
            }
        }
        notifyForegroundService()
    }

    override fun onWatchArchivePoints(points: List<ArchivePointRow>) {
        runCatching {
            db.upsertArchivePoints(points)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchSleepSessions(sessions: List<SleepSessionRow>) {
        runCatching {
            db.upsertSleepSessions(sessions)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchStressRecords(records: List<StressRow>) {
        runCatching {
            db.upsertStressRecords(records)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchBloodPressure(readings: List<BloodPressureRow>) {
        runCatching {
            for (r in readings) db.upsertBloodPressure(r)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchSkinTemp(readings: List<SkinTempRow>) {
        runCatching {
            for (r in readings) db.upsertSkinTemp(r)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchWorkouts(workouts: List<WorkoutRow>) {
        runCatching {
            db.upsertWorkouts(workouts)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchEcgRecords(records: List<EcgRow>) {
        runCatching {
            db.upsertEcgRecords(records)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchHrvRecords(records: List<HrvRow>) {
        runCatching {
            db.upsertHrvRecords(records)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchEmotionRecords(records: List<EmotionRow>) {
        runCatching {
            db.upsertEmotionRecords(records)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchApneaRecords(records: List<ApneaRow>) {
        runCatching {
            db.upsertApneaRecords(records)
            reloadHealthCacheFromDb()
        }
    }

    override fun onWatchSyncFinished(summary: String) {
        postNotice(summary)
        reloadHealthCacheFromDb()
        if (_state.value.config.healthConnectAutoSync && _state.value.healthConnect.grantedCount > 0) {
            syncToHealthConnect(silent = false)
        }
    }

    override fun onWatchAlarms(alarms: List<WatchAlarmModel>) {
        _state.update { it.copy(alarms = alarms) }
    }

    override fun onWatchFaces(faces: List<InstalledFaceModel>) {
        _state.update { it.copy(faces = faces) }
    }

    override fun onWatchMusic(freeMb: Int, songs: List<WatchSongModel>) {
        _state.update { it.copy(watchMusicFreeMb = freeMb, watchSongs = songs) }
    }

    override fun onWatchApps(osInfo: String, apps: List<WatchAppModel>) {
        _state.update { it.copy(watchAppOsInfo = osInfo, watchApps = apps) }
    }

    override fun onWatchQuickReplies(replies: List<String>) {
        updateConfig { it.copy(watchQuickReplies = replies.take(10)) }
        postNotice("Loaded ${replies.size} Quick Replies from Watch D3")
    }

    override fun onWatchCameraEvent(event: Int) {
        val ctx = appContext ?: return
        when (event) {
            1 -> {
                postNotice("Watch opened Remote Camera")
                runCatching {
                    val cam = Intent(MediaStore.INTENT_ACTION_STILL_IMAGE_CAMERA).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    ctx.startActivity(cam)
                }
                ioPool.execute { runCatching { watchClient.setCameraRemote(1) } }
            }
            2 -> {
                postNotice("Watch triggered Camera Shutter!")
                val audio = ctx.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
                audio?.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_CAMERA))
                audio?.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_CAMERA))
                audio?.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_VOLUME_UP))
                audio?.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_VOLUME_UP))
            }
            3 -> {
                postNotice("Watch closed Remote Camera")
                _state.update { it.copy(cameraShutterActive = false) }
            }
        }
    }

    override fun onWatchMediaButton(btnCode: Int) {
        val ctx = appContext ?: return
        val audio = ctx.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
        val key = when (btnCode) {
            1 -> KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
            2 -> KeyEvent.KEYCODE_MEDIA_NEXT
            3 -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
            4 -> {
                audio.adjustVolume(AudioManager.ADJUST_RAISE, AudioManager.FLAG_SHOW_UI)
                return
            }
            5 -> {
                audio.adjustVolume(AudioManager.ADJUST_LOWER, AudioManager.FLAG_SHOW_UI)
                return
            }
            else -> return
        }
        audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, key))
        audio.dispatchMediaKeyEvent(KeyEvent(KeyEvent.ACTION_UP, key))
        postNotice("Watch Media key ($btnCode)")
    }

    override fun onWatchFindPhone() {
        val ctx = appContext ?: return
        postNotice("Watch triggered Find My Phone!")
        runCatching {
            val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
                ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
            val r = RingtoneManager.getRingtone(ctx, uri)
            r?.play()
            ioPool.execute {
                Thread.sleep(3000L)
                runCatching { r?.stop() }
            }
        }
    }

    override fun onWatchTransferProgress(label: String, pct: Int) {
        _state.update { it.copy(transferLabel = label, transferPct = pct) }
    }

    override fun onWatchNotice(msg: String) = postNotice(msg)

    // ── BleHrListener callbacks ──

    override fun onBleScanResults(devices: List<BleHrDevice>) {
        _state.update { it.copy(bleDevices = devices) }
    }

    override fun onBleStatus(connected: Boolean, status: String, deviceName: String) {
        _state.update { it.copy(bleConnected = connected, bleStatus = status) }
        notifyForegroundService()
    }

    override fun onBleSample(bpm: Int, rrMs: List<Int>, contactLost: Boolean, battery: Int?) {
        _state.update {
            it.copy(
                offWrist = contactLost,
                battery = battery ?: it.battery,
            )
        }
        if (bpm > 0 || rrMs.isNotEmpty()) {
            ingestHeartSample(bpm, rrMs, "ble_0x180d")
        }
        bridgeServer.forwardBleSample(bpm, contactLost, battery, rrMs)
    }
}
