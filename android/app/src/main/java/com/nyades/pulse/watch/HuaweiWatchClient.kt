package com.nyades.pulse.watch

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.util.Log
import com.nyades.pulse.NativeCore
import com.nyades.pulse.data.ApneaRow
import com.nyades.pulse.data.ArchivePointRow
import com.nyades.pulse.data.BloodPressureRow
import com.nyades.pulse.data.EcgRow
import com.nyades.pulse.data.EmotionRow
import com.nyades.pulse.data.GpsPointRow
import com.nyades.pulse.data.HrvRow
import com.nyades.pulse.data.PulseConfig
import com.nyades.pulse.data.PulseStore
import com.nyades.pulse.data.SkinTempRow
import com.nyades.pulse.data.SleepSessionRow
import com.nyades.pulse.data.SleepStagePoint
import com.nyades.pulse.data.StressRow
import com.nyades.pulse.data.WorkoutRow
import com.nyades.pulse.studio.StudioDesign
import com.nyades.pulse.studio.StudioRenderer
import com.nyades.pulse.weather.WeatherData
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.TimeZone
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.ZipInputStream

data class BondedWatch(
    val name: String,
    val address: String,
    val likelyHuawei: Boolean,
)

data class WatchAlarmModel(
    val index: Int,
    val enabled: Boolean,
    val hour: Int,
    val minute: Int,
    val repeat: Int,
    val name: String,
)

data class InstalledFaceModel(
    val name: String,
    val version: String,
    val title: String,
    val active: Boolean,
    val isPhoto: Boolean,
    val replaceable: Boolean = false,
)

data class WatchSongModel(
    val id: Int,
    val title: String,
    val artist: String,
)

data class WatchAppModel(
    val packageName: String,
    val name: String,
    val version: String,
)

data class DecodedPacket(
    val sid: Int,
    val cid: Int,
    val encrypted: Boolean,
    val ok: Boolean,
    val resultCode: Long?,
    val body: ByteArray,
)

interface WatchListener {
    fun onWatchStatus(connected: Boolean, status: String, model: String = "", firmware: String = "")
    fun onWatchStage(
        stage: Int, // 0=idle, 1=BT, 2=ID, 3=RFCOMM, 4=Confirm/Auth, 5=Sync/Ready
        detail: String,
        waitingConfirm: Boolean = false,
        confirmSecondsLeft: Int = 0,
        failed: Boolean = false,
    )
    fun onWatchTelemetry(
        bpm: Int? = null,
        rrMs: List<Int> = emptyList(),
        battery: Int? = null,
        steps: Int? = null,
        calories: Int? = null,
        distanceM: Int? = null,
        spo2: Int? = null,
        rhr: Int? = null,
        charging: Boolean? = null,
    )
    fun onWatchArchivePoints(points: List<ArchivePointRow>)
    fun onWatchSleepSessions(sessions: List<SleepSessionRow>)
    fun onWatchStressRecords(records: List<StressRow>)
    fun onWatchBloodPressure(readings: List<BloodPressureRow>)
    fun onWatchSkinTemp(readings: List<SkinTempRow>)
    fun onWatchWorkouts(workouts: List<WorkoutRow>)
    fun onWatchEcgRecords(records: List<EcgRow>)
    fun onWatchHrvRecords(records: List<HrvRow>)
    fun onWatchEmotionRecords(records: List<EmotionRow>)
    fun onWatchApneaRecords(records: List<ApneaRow>)
    fun onWatchSyncFinished(summary: String)
    fun onWatchAlarms(alarms: List<WatchAlarmModel>)
    fun onWatchFaces(faces: List<InstalledFaceModel>)
    fun onWatchMusic(freeMb: Int, songs: List<WatchSongModel>)
    fun onWatchApps(osInfo: String, apps: List<WatchAppModel>)
    fun onWatchQuickReplies(replies: List<String>)
    fun onWatchCameraEvent(event: Int)
    fun onWatchMediaButton(btnCode: Int)
    fun onWatchFindPhone()
    fun onWatchTransferProgress(label: String, pct: Int)
    fun onWatchNotice(msg: String)
}

class HuaweiWatchClient(
    private val context: Context,
    private val store: PulseStore,
    private val listener: WatchListener,
) {
    companion object {
        private const val TAG = "NyadesWatch"
        // Exact Huawei Watch Classic RFCOMM Service UUID (verified with Watch D3 & desktop src/win.rs)
        val HUAWEI_RFCOMM_UUID: UUID = UUID.fromString("82FF3820-8411-400C-B85A-55BDB32CF060")
    }

    private var socket: BluetoothSocket? = null
    private var input: InputStream? = null
    private var output: OutputStream? = null
    private var parserHandle: Long = 0L

    private var sessionKey: ByteArray = ByteArray(0)
    private var useGcm: Boolean = true
    private var sliceSize: Int = 244
    private var authVersion: Int = 1
    private var encryptMethod: Int = 0
    private var connectedMac: String = ""
    private var connectedName: String = ""
    @Volatile
    private var activeHrMode: Int = 0 // 0=off, 1=silentBpm, 2=activeRri

    private val running = AtomicBoolean(false)
    private val connected = AtomicBoolean(false)
    private val connecting = AtomicBoolean(false)
    private val cancelRequested = AtomicBoolean(false)
    private val pausedForBridge = AtomicBoolean(false)
    private val notifSeq = AtomicInteger(100)
    private val p2pSeq = AtomicInteger(1)
    private val writeLock = Any()
    private val parserLock = Any()
    private val syncLock = Any()
    private val keepaliveBusy = AtomicBoolean(false)

    private val inbox = LinkedBlockingQueue<DecodedPacket>()
    private val uploadInbox = LinkedBlockingQueue<DecodedPacket>()
    private val downloadInbox = LinkedBlockingQueue<DecodedPacket>()
    private var readerThread: Thread? = null

    fun isConnected(): Boolean = connected.get()
    fun isConnecting(): Boolean = connecting.get()

    @SuppressLint("MissingPermission")
    fun listBondedDevices(): List<BondedWatch> {
        val mgr = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager ?: return emptyList()
        val adapter = mgr.adapter ?: return emptyList()
        return runCatching {
            adapter.bondedDevices.orEmpty().map { dev ->
                val name = dev.name ?: dev.address
                val lower = name.lowercase()
                val huawei = lower.contains("huawei") || lower.contains("watch") || lower.contains("band") || lower.contains("honor")
                BondedWatch(name = name, address = dev.address, likelyHuawei = huawei)
            }.sortedByDescending { it.likelyHuawei }
        }.getOrDefault(emptyList())
    }

    fun cancelConnect() {
        cancelRequested.set(true)
        disconnect()
        listener.onWatchStage(0, "Cancelled", failed = false)
        listener.onWatchStatus(false, "Disconnected")
    }

    @SuppressLint("MissingPermission")
    fun connect(mac: String, huaweiId: String, forceRepair: Boolean, liveHr: Boolean, activeRri: Boolean) {
        if (!connecting.compareAndSet(false, true)) {
            Log.i(TAG, "Ignoring duplicate connect tap while handshake is already running")
            return
        }
        try {
            cancelRequested.set(false)
            pausedForBridge.set(false)
            disconnectInternal()

            // ── Stage 1: Bluetooth & Watch pre-check (BEFORE touching RFCOMM!) ──
            listener.onWatchStage(1, "Checking Bluetooth & paired watch…")
            val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
            if (adapter == null || !adapter.isEnabled) {
                failStage(1, "Turn on Bluetooth first")
                return
            }
            val cleanMac = mac.trim().uppercase()
            if (cleanMac.isEmpty()) {
                failStage(1, "Select your paired Huawei Watch first")
                return
            }
            val bonded = runCatching { adapter.bondedDevices.orEmpty().any { it.address.equals(cleanMac, true) } }.getOrDefault(false)
            if (!bonded) {
                failStage(1, "Pair your watch in Android Bluetooth Settings first")
                return
            }

            // ── Stage 2: Huawei ID pre-check (NEVER open RFCOMM without valid Huawei ID!) ──
            listener.onWatchStage(2, "Checking Huawei ID…")
            val cleanId = huaweiId.trim()
            if (cleanId.length !in 6..32 || !cleanId.all { it.isDigit() }) {
                failStage(2, "Enter your numeric Huawei ID (6–32 digits) first — required by Watch D3")
                return
            }

            if (forceRepair) {
                Log.i(TAG, "Force re-pair requested: rotating device_id & clearing cached HiChain token")
                store.clearHiChainToken(cleanMac)
                store.rotateDeviceId()
            }

            // ── Stage 3: Open RFCOMM channel ──
            listener.onWatchStage(3, "Opening encrypted RFCOMM channel…")
            listener.onWatchStatus(false, "Opening RFCOMM channel…")
            val device: BluetoothDevice = adapter.getRemoteDevice(cleanMac)
            connectedMac = cleanMac
            connectedName = device.name ?: cleanMac

            var attempt = 0
            while (attempt < 2) {
                if (cancelRequested.get()) throw IOException("Cancelled")
                attempt++
                runCatching { adapter.cancelDiscovery() }
                Log.i(TAG, "Opening RFCOMM attempt #$attempt to $connectedName")
                val sock = device.createRfcommSocketToServiceRecord(HUAWEI_RFCOMM_UUID)
                try {
                    sock.connect()
                } catch (ce: IOException) {
                    runCatching { sock.close() }
                    if (attempt == 1 && !cancelRequested.get()) {
                        Log.w(TAG, "RFCOMM connect attempt #1 failed (${ce.message}), retrying after 750ms…")
                        listener.onWatchStage(3, "RFCOMM busy — retrying channel…")
                        Thread.sleep(750L)
                        continue
                    }
                    val raw = ce.message ?: "RFCOMM connect failed"
                    if (raw.contains("read failed", ignoreCase = true) || raw.contains("socket might closed", ignoreCase = true)) {
                        throw IOException("Watch Bluetooth channel busy (PC Bridge or Huawei Health may hold it) — retry in a moment")
                    }
                    throw ce
                }
                socket = sock
                input = sock.inputStream
                output = sock.outputStream
                synchronized(parserLock) {
                    if (parserHandle != 0L) NativeCore.nativeParserClose(parserHandle)
                    parserHandle = NativeCore.nativeParserCreate()
                }
                sessionKey = ByteArray(0)
                inbox.clear()
                uploadInbox.clear()
                running.set(true)
                startReaderThread()

                // Brief settle so Watch D3 RFCOMM mux is ready for 01/01
                Thread.sleep(160L)
                if (cancelRequested.get()) throw IOException("Cancelled")

                val retryWithFreshDeviceId = handshakeAndPostAuth(cleanId, liveHr, activeRri)
                if (retryWithFreshDeviceId && attempt == 1) {
                    Log.i(TAG, "Watch asked for Reconnect but phone had no token — rotating device_id and retrying fresh pair")
                    disconnectInternal()
                    store.clearHiChainToken(cleanMac)
                    store.rotateDeviceId()
                    Thread.sleep(450L)
                    continue
                }
                return
            }
        } catch (e: Exception) {
            val msg = e.message ?: "Connection failed"
            Log.e(TAG, "Connect failed: $msg")
            disconnectInternal()
            if (cancelRequested.get()) {
                listener.onWatchStage(0, "Cancelled", failed = false)
                listener.onWatchStatus(false, "Disconnected")
            } else {
                val stage = when {
                    msg.contains("Huawei ID", ignoreCase = true) -> 2
                    msg.contains("confirm", ignoreCase = true) || msg.contains("HiChain", ignoreCase = true) || msg.contains("PIN", ignoreCase = true) -> 4
                    msg.contains("RFCOMM", ignoreCase = true) || msg.contains("Bluetooth channel", ignoreCase = true) || msg.contains("read failed", ignoreCase = true) || msg.contains("01/01", ignoreCase = true) || msg.contains("socket", ignoreCase = true) -> 3
                    else -> 5
                }
                failStage(stage, msg)
            }
        } finally {
            connecting.set(false)
        }
    }

    private fun failStage(stage: Int, msg: String) {
        listener.onWatchStage(stage, msg, waitingConfirm = false, confirmSecondsLeft = 0, failed = true)
        listener.onWatchStatus(false, msg)
    }

    /** Yields the Bluetooth RFCOMM link cleanly so PcBridgeServer can tunnel raw bytes to Windows PC. */
    fun releaseForBridge() {
        stopLiveHrBeforeClose()
        pausedForBridge.set(true)
        cancelRequested.set(true)
        disconnectInternal()
        listener.onWatchStage(0, "PC Bridge owns Watch RFCOMM")
        listener.onWatchStatus(false, "Paused — PC Bridge owns Watch RFCOMM")
    }

    fun isPausedForBridge(): Boolean = pausedForBridge.get()

    fun clearBridgePause() {
        pausedForBridge.set(false)
    }

    fun disconnect() {
        stopLiveHrBeforeClose()
        cancelRequested.set(true)
        disconnectInternal()
        listener.onWatchStage(0, "Disconnected")
        listener.onWatchStatus(false, "Disconnected")
    }

    private fun stopLiveHrBeforeClose() {
        if (!connected.get()) return
        if (activeHrMode == 0) return
        activeHrMode = 0
        runCatching {
            sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x04), encrypt = true, sliced = false)
            Thread.sleep(90L)
            sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x02, 0x02, 0x01, 0x02), encrypt = true, sliced = false)
            Thread.sleep(120L)
        }
    }

    private fun disconnectInternal() {
        running.set(false)
        connected.set(false)
        runCatching { socket?.close() }
        socket = null
        input = null
        output = null
        readerThread?.interrupt()
        readerThread = null
        synchronized(parserLock) {
            if (parserHandle != 0L) {
                NativeCore.nativeParserClose(parserHandle)
                parserHandle = 0L
            }
        }
        sessionKey = ByteArray(0)
        activeHrMode = 0
        inbox.clear()
        uploadInbox.clear()
        downloadInbox.clear()
    }

    private fun startReaderThread() {
        val stream = input ?: return
        readerThread = Thread({
            val buf = ByteArray(4096)
            while (running.get()) {
                try {
                    val n = stream.read(buf)
                    if (n <= 0) break
                    val chunk = buf.copyOf(n)
                    val jsonStr = synchronized(parserLock) {
                        if (parserHandle == 0L) "[]"
                        else NativeCore.nativeParserFeed(parserHandle, chunk, sessionKey, useGcm)
                    }
                    val arr = JSONArray(jsonStr)
                    for (i in 0 until arr.length()) {
                        val obj = arr.getJSONObject(i)
                        val pkt = DecodedPacket(
                            sid = obj.getInt("sid"),
                            cid = obj.getInt("cid"),
                            encrypted = obj.getBoolean("encrypted"),
                            ok = obj.getBoolean("ok"),
                            resultCode = if (obj.isNull("result_code")) null else obj.getLong("result_code"),
                            body = NativeCore.hexToBytes(obj.getString("body_hex")),
                        )
                        Log.d(TAG, "RX %02X/%02X enc=%b ok=%b len=%d".format(pkt.sid, pkt.cid, pkt.encrypted, pkt.ok, pkt.body.size))
                        dispatchIncoming(pkt)
                    }
                } catch (_: IOException) {
                    break
                } catch (_: Exception) {
                    break
                }
            }
            if (running.getAndSet(false)) {
                connected.set(false)
                if (!pausedForBridge.get() && !connecting.get()) {
                    listener.onWatchStage(0, "Watch disconnected")
                    listener.onWatchStatus(false, "Watch disconnected")
                }
            }
        }, "huawei-rfcomm-rx").apply {
            isDaemon = true
            start()
        }
    }

    private fun dispatchIncoming(pkt: DecodedPacket) {
        if (!connected.get()) {
            inbox.offer(pkt)
            return
        }
        if (pkt.sid == 0x28 || (pkt.sid == 0x25 && pkt.cid == 0x09)) {
            uploadInbox.offer(pkt)
            return
        }
        if (pkt.sid == 0x2C && pkt.cid == 0x05) {
            downloadInbox.offer(pkt)
            return
        }
        when ((pkt.sid shl 8) or pkt.cid) {
            0x1903 -> {
                val j = JSONObject(NativeCore.nativeParseTelemetry(0x19, 0x03, pkt.body))
                val arr = j.optJSONArray("bpms")
                if (arr != null && arr.length() > 0) {
                    listener.onWatchTelemetry(bpm = arr.getInt(arr.length() - 1))
                }
            }
            0x1905 -> {
                val j = JSONObject(NativeCore.nativeParseTelemetry(0x19, 0x05, pkt.body))
                val arr = j.optJSONArray("rr")
                if (arr != null && arr.length() > 0) {
                    val rr = List(arr.length()) { arr.getInt(it) }.sorted()
                    val med = rr[rr.size / 2].coerceAtLeast(300)
                    val bpm = (60_000.0 / med).toInt().coerceIn(30, 230)
                    listener.onWatchTelemetry(bpm = bpm, rrMs = rr)
                }
            }
            0x0B01 -> {
                listener.onWatchFindPhone()
                sendPacket(0x0B, 0x02, byteArrayOf(0x01, 0x01, 0x02), encrypt = true, sliced = false)
            }
            0x2501, 0x2503 -> {
                sendPacket(0x25, pkt.cid, okTlv(), encrypt = true, sliced = false)
                if (pkt.cid == 0x03 && pkt.body.size >= 3 && pkt.body[0].toInt() == 1) {
                    val btn = pkt.body[2].toInt() and 0xFF
                    listener.onWatchMediaButton(btn)
                }
            }
            0x2705 -> sendPacket(0x27, 0x05, okTlv(), encrypt = true, sliced = false)
            0x0F03, 0x0F04 -> sendPacket(0x0F, pkt.cid, okTlv(), encrypt = true, sliced = false)
            0x3401 -> {
                val j = JSONObject(NativeCore.nativeParseTelemetry(0x34, 0x01, pkt.body))
                when (j.optString("p2p")) {
                    "battery" -> {
                        val bat = if (j.isNull("battery")) null else j.optInt("battery", -1).takeIf { it in 0..100 }
                        val chg = when (j.optString("charging")) {
                            "ON" -> true
                            "OFF" -> false
                            else -> null
                        }
                        if (bat != null || chg != null) {
                            listener.onWatchTelemetry(battery = bat, charging = chg)
                        }
                    }
                    "dict_sync" -> {
                        val seq = j.optInt("seq", 0)
                        val src = j.optString("src", "hw.watch.health.filesync")
                        val dst = j.optString("dst", "hw.unitedevice.datadictionarysync")
                        runCatching {
                            val ack = NativeCore.nativeBuildP2pAck(seq, dst, src, 0xCF)
                            sendPacket(0x34, 0x01, ack, encrypt = true, sliced = false)
                        }
                        val recs = j.optJSONArray("records")
                        if (recs != null && recs.length() > 0) {
                            handleDictSyncRecords(recs)
                        }
                    }
                    "quick_replies" -> {
                        val seq = j.optInt("seq", 0)
                        val src = j.optString("src", "com.huawei.watch.home")
                        val dst = j.optString("dst", "hw.unitedevice.smsquick")
                        runCatching {
                            val ack = NativeCore.nativeBuildP2pAck(seq, dst, src, 0xCF)
                            sendPacket(0x34, 0x01, ack, encrypt = true, sliced = false)
                        }
                        val arr = j.optJSONArray("replies")
                        if (arr != null && arr.length() > 0) {
                            val list = List(arr.length()) { arr.getString(it) }.filter { it.isNotBlank() }
                            if (list.isNotEmpty()) listener.onWatchQuickReplies(list)
                        }
                    }
                    else -> inbox.offer(pkt)
                }
            }
            0x0129 -> {
                // 01/29 Remote Camera Shutter event from Watch D3 -> ACK immediately!
                runCatching { sendPacket(0x01, 0x29, okTlv(), encrypt = true, sliced = false) }
                val ev = NativeCore.nativeParseCameraEvent(pkt.body)
                if (ev in 1..3) listener.onWatchCameraEvent(ev)
            }
            0x0110 -> {
                // 01/10 PhoneInfo query from Watch D3 -> mirror every requested tag cleanly like desktop src/watch.rs
                if (pkt.body.size > 6) {
                    val reqTags = parseSimpleTlv(pkt.body)
                    val out = java.io.ByteArrayOutputStream()
                    for (tag in reqTags.keys) {
                        when (tag) {
                            0x00, 0x0F, 0x7F -> Unit
                            0x02, 0x04, 0x15 -> { out.write(tag); out.write(0) }
                            0x08 -> { out.write(0x08); out.write(2); out.write('1'.code); out.write('4'.code) }
                            0x11 -> {
                                out.write(0x11); out.write(4)
                                val v = 1_600_103_320
                                out.write((v ushr 24) and 0xFF); out.write((v ushr 16) and 0xFF)
                                out.write((v ushr 8) and 0xFF); out.write(v and 0xFF)
                            }
                            else -> { out.write(tag); out.write(1); out.write(0) }
                        }
                    }
                    val ans = out.toByteArray()
                    if (ans.isNotEmpty()) {
                        runCatching { sendPacket(0x01, 0x10, ans, encrypt = true, sliced = false) }
                    }
                }
            }
            0x1A06 -> listener.onWatchNotice("Safety: ignored account-reset prompt (1A/06)")
            else -> inbox.offer(pkt)
        }
    }

    private fun okTlv(): ByteArray = byteArrayOf(0x7F, 0x04, 0x00, 0x01, 0x86.toByte(), 0xA0.toByte())

    fun sendPacket(sid: Int, cid: Int, body: ByteArray, encrypt: Boolean, sliced: Boolean) {
        val frames = NativeCore.nativeBuildFrames(
            sid, cid, body, sessionKey, useGcm, encrypt, sliced, sliceSize,
        )
        if (frames.isEmpty()) throw IOException("Failed to encode LinkLayer frame %02X/%02X".format(sid, cid))
        Log.d(TAG, "TX %02X/%02X enc=%b sliced=%b bytes=%d".format(sid, cid, encrypt, sliced, frames.size))
        synchronized(writeLock) {
            val out = output ?: throw IOException("RFCOMM output closed")
            out.write(frames)
            out.flush()
        }
    }

    private fun waitFor(
        sid: Int,
        cid: Int,
        timeoutMs: Long,
        onTickSecondsLeft: ((Int) -> Unit)? = null,
    ): DecodedPacket {
        val deadline = System.currentTimeMillis() + timeoutMs
        var lastSec = -1
        while (running.get() && !cancelRequested.get() && System.currentTimeMillis() < deadline) {
            val remMs = (deadline - System.currentTimeMillis()).coerceAtLeast(1L)
            if (onTickSecondsLeft != null) {
                val sec = ((remMs + 999L) / 1000L).toInt()
                if (sec != lastSec) {
                    lastSec = sec
                    onTickSecondsLeft(sec)
                }
            }
            val pkt = inbox.poll(remMs.coerceAtMost(250L), TimeUnit.MILLISECONDS) ?: continue
            if (pkt.sid == sid && pkt.cid == cid) return pkt
        }
        if (cancelRequested.get()) throw IOException("Cancelled")
        throw IOException("Timeout waiting for watch reply %02X/%02X".format(sid, cid))
    }

    private fun request(
        sid: Int,
        cid: Int,
        body: ByteArray,
        encrypt: Boolean,
        sliced: Boolean,
        timeoutMs: Long = 8000L,
    ): DecodedPacket {
        inbox.clear()
        sendPacket(sid, cid, body, encrypt, sliced)
        return waitFor(sid, cid, timeoutMs)
    }

    /** Returns `true` only when caller should rotate device_id and retry once cleanly. */
    private fun handshakeAndPostAuth(
        huaweiId: String,
        liveHr: Boolean,
        activeRri: Boolean,
    ): Boolean {
        val nowSecs = System.currentTimeMillis() / 1000L
        val tzSecs = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
        val devId = store.getOrCreateDeviceId()

        // 1. 01/01 LinkParams (retry once on brief wake-up lag)
        listener.onWatchStage(3, "Negotiating LinkLayer v2 (01/01)…")
        val lpReq = NativeCore.nativeBuildD3PostAuth(0, "", ByteArray(0), nowSecs, tzSecs)
        val lp = try {
            request(0x01, 0x01, lpReq, encrypt = false, sliced = false, timeoutMs = 4000L)
        } catch (_: IOException) {
            Log.w(TAG, "01/01 first try timed out, retrying once…")
            request(0x01, 0x01, lpReq, encrypt = false, sliced = false, timeoutMs = 6000L)
        }
        val linkJson = JSONObject(NativeCore.nativeParseLinkInfo(lp.body))
        if (!linkJson.optBoolean("ok")) throw IOException("Malformed LinkParams from watch")
        sliceSize = linkJson.optInt("slice_size", 244)
        authVersion = linkJson.optInt("auth_version", 1)
        encryptMethod = linkJson.optInt("encrypt_method", 0)
        useGcm = linkJson.optBoolean("uses_gcm", true)
        Log.i(TAG, "LinkInfo: slice=$sliceSize authVer=$authVersion encMethod=$encryptMethod gcm=$useGcm")

        // 2. 01/33 SecurityNeg
        listener.onWatchStage(3, "Negotiating Watch security route (01/33)…")
        val snBody = NativeCore.nativeBuildSecurityNeg(devId, encryptMethod)
        var route = -1
        for (attempt in 0..1) {
            val sn = request(0x01, 0x33, snBody, encrypt = false, sliced = false)
            route = NativeCore.nativeParseAuthRoute(sn.body)
            Log.i(TAG, "SecurityNeg attempt=$attempt route=$route ok=${sn.ok}")
            if (route == 3 && attempt == 0) continue
            break
        }
        if (route == 4) throw IOException("Watch screen is locked — unlock your Watch and tap Connect")

        val savedTok = store.getHiChainToken(connectedMac)
        val doFreshPair = when (route) {
            1 -> true
            2 -> {
                if (savedTok.isEmpty()) {
                    return true // Ask outer loop to rotate device_id & re-run fresh pair cleanly
                }
                false
            }
            else -> throw IOException("Watch declined connection route ($route)")
        }

        // ── Stage 4: Watch Confirmation & HiChain Auth ──
        val derivedKey: ByteArray = if (doFreshPair) {
            Log.i(TAG, "Starting fresh HiChain pair: sending 01/2C watch confirmation prompt")
            listener.onWatchStage(4, "Tap ✓ on your Watch screen to confirm!", waitingConfirm = true, confirmSecondsLeft = 60)
            listener.onWatchStatus(false, "Tap ✓ on Watch screen to confirm!")
            inbox.clear()
            sendPacket(0x01, 0x2C, byteArrayOf(0x01, 0x00), encrypt = false, sliced = false)
            val pinPkt = waitFor(0x01, 0x2C, 60_000L) { sec ->
                listener.onWatchStage(4, "Tap ✓ on your Watch screen to confirm!", waitingConfirm = true, confirmSecondsLeft = sec)
            }
            Log.i(TAG, "Watch confirmed 01/2C! Running HiChain op=1 + op=2")
            listener.onWatchStage(4, "Watch confirmed! Deriving encrypted session…", waitingConfirm = false)
            val op1Key = NativeCore.nativeDerivePinKey(authVersion, encryptMethod, pinPkt.body)
            if (op1Key.isEmpty()) throw IOException("Failed to decrypt Watch PIN reply")
            val tok = runHiChain(1, op1Key, devId)
            store.saveHiChainToken(connectedMac, tok)
            runHiChain(2, tok, devId)
        } else {
            Log.i(TAG, "Resuming saved HiChain session (op=2)")
            listener.onWatchStage(4, "Resuming encrypted HiChain session…")
            try {
                runHiChain(2, savedTok, devId)
            } catch (e: Exception) {
                if ((e.message ?: "").contains("rejected", ignoreCase = true)) {
                    Log.w(TAG, "Saved HiChain token rejected — rotating device_id for fresh pair")
                    return true
                }
                throw e
            }
        }
        sessionKey = derivedKey
        Log.i(TAG, "HiChain session key established (${sessionKey.size} bytes)")

        // ── Stage 5: Mandatory D3 Post-Auth Sync ──
        listener.onWatchStage(5, "Verifying Watch firmware & syncing clock…")
        val vPkt = request(0x01, 0x07, NativeCore.nativeBuildD3PostAuth(1, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val pInfo = JSONObject(NativeCore.nativeParseProductInfo(vPkt.body))
        val model = pInfo.optString("model", connectedName).ifBlank { connectedName }
        val fw = pInfo.optString("firmware", "")
        Log.i(TAG, "01/07 ProductInfo: model=$model fw=$fw")

        request(0x01, 0x05, NativeCore.nativeBuildD3PostAuth(2, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val svPkt = request(0x01, 0x02, NativeCore.nativeBuildD3PostAuth(3, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val cmdReq = NativeCore.nativeBuildD3PostAuth(4, "", svPkt.body, nowSecs, tzSecs)
        request(0x01, 0x03, cmdReq, true, true)
        runCatching { request(0x01, 0x37, NativeCore.nativeBuildD3PostAuth(5, "", ByteArray(0), nowSecs, tzSecs), true, false, 3000L) }

        listener.onWatchStage(5, "Confirming Huawei ID binding…")
        val bindPkt = request(0x1A, 0x05, NativeCore.nativeBuildD3PostAuth(8, huaweiId, ByteArray(0), nowSecs, tzSecs), true, false)
        val bindRes = NativeCore.nativeCheckBinding(bindPkt.body)
        Log.i(TAG, "1A/05 Huawei ID binding result=$bindRes")
        if (bindRes == 1) {
            throw IOException("Huawei ID mismatch — enter the exact numeric Huawei ID bound to this watch")
        }
        if (bindRes != 0) {
            throw IOException("Watch did not confirm Huawei ID binding")
        }

        request(0x01, 0x31, NativeCore.nativeBuildD3PostAuth(9, "", ByteArray(0), nowSecs, tzSecs), true, false, 5000L)
        Log.i(TAG, "01/31 setup status confirmed! Watch session READY.")

        connected.set(true)
        listener.onWatchStage(5, "Connected · $model ($fw)")
        listener.onWatchStatus(true, "Connected · $model", model, fw)

        // Register built-in notification packages + enable push channel (02/08 {01:1})
        runCatching {
            val sw = NativeCore.nativeBuildAppSwitches("")
            sendPacket(0x02, 0x0B, sw, encrypt = true, sliced = true)
            sendPacket(0x02, 0x08, byteArrayOf(0x01, 0x01, 0x01), encrypt = true, sliced = false)
        }

        runCatching { syncHealth() }
        if (liveHr) {
            runCatching { setLiveHr(true, activeRri) }
        } else {
            // Ensure any leftover Live HR stream from a prior session is cleanly extinguished on Watch D3
            runCatching { setLiveHr(false, false) }
        }
        runCatching { refreshAlarms() }
        runCatching { refreshFaces() }
        runCatching { refreshMusic() }
        runCatching { refreshApps() }
        return false
    }

    private fun runHiChain(op: Int, key: ByteArray, devId: String): ByteArray {
        val reqId = System.currentTimeMillis()
        val startJson = JSONObject(NativeCore.nativeHiChainStart(op, key, devId, reqId))
        if (!startJson.optBoolean("ok")) {
            throw IOException(startJson.optString("error", "HiChain start failed"))
        }
        val handle = startJson.getLong("handle")
        var nextTlv = NativeCore.hexToBytes(startJson.getString("tlv_hex"))
        var step = 0
        while (step < 6) {
            val timeout = if (op == 1 && step == 0) 90_000L else 12_000L
            Log.i(TAG, "HiChain op=$op step=${step + 1} sending…")
            val reply = request(0x01, 0x28, nextTlv, encrypt = false, sliced = true, timeoutMs = timeout)
            val stepJson = JSONObject(NativeCore.nativeHiChainStep(handle, reply.body))
            if (!stepJson.optBoolean("ok")) {
                throw IOException(stepJson.optString("error", "HiChain step failed"))
            }
            val data = NativeCore.hexToBytes(stepJson.getString("data_hex"))
            if (stepJson.optBoolean("done")) {
                Log.i(TAG, "HiChain op=$op completed cleanly!")
                return data
            }
            nextTlv = data
            step++
        }
        throw IOException("HiChain op=$op did not complete")
    }

    fun setLiveHr(enable: Boolean, activeRri: Boolean) {
        if (!connected.get()) return
        synchronized(syncLock) {
            if (!connected.get()) return
            if (!enable) {
                // Stop BOTH ActiveRri (01=4) and SilentBpm (01=2, 02=2) cleanly so every live PPG stream stops!
                activeHrMode = 0
                sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x04), encrypt = true, sliced = false)
                runCatching {
                    Thread.sleep(100L)
                    sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x02, 0x02, 0x01, 0x02), encrypt = true, sliced = false)
                }
                listener.onWatchNotice("Live HR stream stopped on Watch D3")
                return
            }
            // Watch D3 treats SilentBpm (19/03) and ActiveRri (19/05) as two independent streams.
            // Always stop the opposite mode BEFORE starting the newly selected mode so turning off
            // Beat-by-Beat immediately terminates ActiveRri measurement on the watch.
            if (activeRri) {
                sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x02, 0x02, 0x01, 0x02), encrypt = true, sliced = false)
                runCatching { Thread.sleep(120L) }
                activeHrMode = 2
                sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x03), encrypt = true, sliced = false)
                listener.onWatchNotice("Beat-by-Beat HRV (RR) active on Watch D3")
            } else {
                sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x04), encrypt = true, sliced = false)
                runCatching { Thread.sleep(120L) }
                activeHrMode = 1
                sendPacket(0x19, 0x01, byteArrayOf(0x01, 0x01, 0x01, 0x02, 0x01, 0x02), encrypt = true, sliced = false)
                listener.onWatchNotice("Live HR (5s) active · Beat-by-Beat stopped")
            }
        }
    }

    /**
     * Lightweight LinkLayer v2 heartbeat (01/08 battery + 07/03 totals) every ~45s so Watch D3
     * never drops an idle RFCOMM socket when Live HR is OFF, and dead sockets are detected immediately.
     */
    fun keepalivePing(): Boolean {
        if (!connected.get()) return false
        if (!keepaliveBusy.compareAndSet(false, true)) return true
        return try {
            synchronized(syncLock) {
                if (!connected.get()) return false
                val bp = request(0x01, 0x08, byteArrayOf(0x01, 0x00), true, false, 4000L)
                val bj = JSONObject(NativeCore.nativeParseTelemetry(0x01, 0x08, bp.body))
                val bat = if (bj.isNull("battery")) null else bj.optInt("battery", -1).takeIf { it in 0..100 }
                val fp = runCatching { request(0x07, 0x03, byteArrayOf(0x01, 0x00), true, false, 3500L) }.getOrNull()
                var steps: Int? = null
                var cal: Int? = null
                var dist: Int? = null
                if (fp != null) {
                    val fj = JSONObject(NativeCore.nativeParseTelemetry(0x07, 0x03, fp.body))
                    steps = if (fj.isNull("steps")) null else fj.optInt("steps")
                    cal = if (fj.isNull("calories")) null else fj.optInt("calories")
                    dist = if (fj.isNull("distance")) null else fj.optInt("distance")
                }
                if (bat != null || steps != null || cal != null || dist != null) {
                    listener.onWatchTelemetry(battery = bat, steps = steps, calories = cal, distanceM = dist)
                }
                true
            }
        } catch (e: Exception) {
            Log.w(TAG, "Keepalive ping failed (${e.message}) — closing dead RFCOMM socket for auto-reconnect")
            disconnectInternal()
            if (!pausedForBridge.get() && !connecting.get()) {
                listener.onWatchStatus(false, "Reconnecting to Watch D3…")
            }
            false
        } finally {
            keepaliveBusy.set(false)
        }
    }

    fun syncTime() {
        if (!connected.get()) return
        val nowSecs = System.currentTimeMillis() / 1000L
        val tzSecs = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
        val body = NativeCore.nativeBuildD3PostAuth(2, "", ByteArray(0), nowSecs, tzSecs)
        request(0x01, 0x05, body, encrypt = true, sliced = false, timeoutMs = 5000L)
        listener.onWatchNotice("Watch time synced")
    }

    private fun handleDictSyncRecords(recs: JSONArray) {
        val bpList = mutableListOf<BloodPressureRow>()
        val tempList = mutableListOf<SkinTempRow>()
        val hrvList = mutableListOf<HrvRow>()
        val emoList = mutableListOf<EmotionRow>()
        val apneaList = mutableListOf<ApneaRow>()
        for (i in 0 until recs.length()) {
            val r = recs.optJSONObject(i) ?: continue
            val dictClass = r.optInt("dict_class", 0)
            val tsMs = r.optLong("start_ms", 0L)
            val vals = r.optJSONArray("values") ?: continue
            val map = mutableMapOf<Int, Double>()
            for (k in 0 until vals.length()) {
                val pair = vals.optJSONArray(k) ?: continue
                if (pair.length() >= 2) {
                    map[pair.optInt(0)] = pair.optDouble(1)
                }
            }
            Log.d(TAG, "DictSync class=$dictClass ts=$tsMs fields=$map")
            when (dictClass) {
                10002 -> {
                    // Blood Pressure: 2006=systolic, 2007=diastolic, 10002537=cuff pulse (Watch D3 verified!)
                    val sys = (map[2006] ?: map[100021] ?: map[1])?.toInt() ?: continue
                    val dia = (map[2007] ?: map[100022] ?: map[2])?.toInt() ?: continue
                    val pulse = (map[10002537] ?: map[2002] ?: map[2018] ?: map[2008] ?: map[100023])?.toInt()?.takeIf { it in 30..230 }
                    if (sys in 60..250 && dia in 35..170 && sys > dia) {
                        bpList.add(
                            BloodPressureRow(
                                tsMs = tsMs,
                                systolic = sys,
                                diastolic = dia,
                                pulse = pulse,
                                posture = "sitting",
                                location = "left_wrist",
                                source = "watch_d3",
                            ),
                        )
                    }
                }
                400012 -> {
                    // Skin Temperature (Watch D3 verified tag 400012430 = IEEE f64 °C)
                    val temp = (map[400012430] ?: map[4000121] ?: map[2104] ?: map.values.firstOrNull())?.toFloat() ?: continue
                    val norm = if (temp > 100f) temp / 10f else temp
                    if (norm in 20f..44f) {
                        tempList.add(SkinTempRow(tsMs = tsMs, tempC = norm, source = "watch_d3"))
                    }
                }
                500044 -> {
                    // Daytime HRV RMSSD (Watch D3 tag 500044831)
                    val rmssd = (map[500044831] ?: map.values.firstOrNull())?.toFloat() ?: continue
                    if (rmssd in 1f..250f) {
                        hrvList.add(HrvRow(tsMs = tsMs, rmssdMs = rmssd))
                    }
                }
                500031 -> {
                    // Emotion (500031195=status, 500031347=valence, 500031842=arousal)
                    val status = (map[500031195] ?: map[500031160] ?: map.values.firstOrNull())?.toInt() ?: continue
                    val valence = map[500031347]?.toInt()
                    val arousal = map[500031842]?.toInt()
                    emoList.add(EmotionRow(tsMs = tsMs, status = status, valence = valence, arousal = arousal))
                }
                500002 -> {
                    // Sleep Apnea risk level (500002847)
                    val level = (map[500002847] ?: map.values.firstOrNull())?.toInt() ?: continue
                    apneaList.add(ApneaRow(tsMs = tsMs, level = level))
                }
            }
        }
        if (bpList.isNotEmpty()) listener.onWatchBloodPressure(bpList)
        if (tempList.isNotEmpty()) listener.onWatchSkinTemp(tempList)
        if (hrvList.isNotEmpty()) listener.onWatchHrvRecords(hrvList)
        if (emoList.isNotEmpty()) listener.onWatchEmotionRecords(emoList)
        if (apneaList.isNotEmpty()) listener.onWatchApneaRecords(apneaList)
    }

    fun syncHealth() {
        if (!connected.get()) return
        synchronized(syncLock) {
            if (!connected.get()) return
            val nowSecs = System.currentTimeMillis() / 1000L
            var gotArchive = 0
            var gotSleep = 0
            var gotStress = 0
            var gotWorkouts = 0

            // 1. Battery (01/08)
            runCatching {
                val bp = request(0x01, 0x08, byteArrayOf(0x01, 0x00), true, false, 4000L)
                val bj = JSONObject(NativeCore.nativeParseTelemetry(0x01, 0x08, bp.body))
                val bat = if (bj.isNull("battery")) null else bj.optInt("battery", -1).takeIf { it in 0..100 }
                if (bat != null) listener.onWatchTelemetry(battery = bat)
            }

            // 2. Today's Activity Totals (07/03: steps, calories, distance)
            runCatching {
                val fp = request(0x07, 0x03, byteArrayOf(0x01, 0x00), true, false, 4000L)
                val fj = JSONObject(NativeCore.nativeParseTelemetry(0x07, 0x03, fp.body))
                val steps = if (fj.isNull("steps")) null else fj.optInt("steps")
                val cal = if (fj.isNull("calories")) null else fj.optInt("calories")
                val dist = if (fj.isNull("distance")) null else fj.optInt("distance")
                if (steps != null || cal != null || dist != null) {
                    listener.onWatchTelemetry(steps = steps, calories = cal, distanceM = dist)
                }
            }

            // 3. 24h Continuous Archive HR / Resting HR / SpO2 (07/0A + 07/0B)
            runCatching {
                val cntReq = NativeCore.nativeBuildArchiveCountReq(nowSecs - 86_400L, nowSecs)
                val cntPkt = request(0x07, 0x0A, cntReq, true, false, 4000L)
                val totalFrames = NativeCore.nativeParseArchiveCount(cntPkt.body)
                if (totalFrames > 0) {
                    val startIdx = (totalFrames - 32).coerceAtLeast(0)
                    val points = mutableListOf<ArchivePointRow>()
                    var latestSpo2: Int? = null
                    var latestRhr: Int? = null
                    for (idx in startIdx until totalFrames) {
                        if (!connected.get()) break
                        val fReq = NativeCore.nativeBuildArchiveFrameReq(idx)
                        val sp = runCatching { request(0x07, 0x0B, fReq, true, false, 3500L) }.getOrNull() ?: continue
                        val arr = JSONArray(NativeCore.nativeParseArchiveSamples(sp.body))
                        for (i in 0 until arr.length()) {
                            val o = arr.getJSONObject(i)
                            val bpm = if (o.isNull("bpm")) null else o.optInt("bpm")
                            val rhr = if (o.isNull("rest_hr")) null else o.optInt("rest_hr")
                            val spo2 = if (o.isNull("spo2")) null else o.optInt("spo2")
                            points.add(ArchivePointRow(o.getLong("epoch_secs"), bpm, rhr, spo2))
                            if (spo2 != null) latestSpo2 = spo2
                            if (rhr != null) latestRhr = rhr
                        }
                    }
                    gotArchive = points.size
                    if (points.isNotEmpty()) listener.onWatchArchivePoints(points)
                    if (latestSpo2 != null || latestRhr != null) {
                        listener.onWatchTelemetry(spo2 = latestSpo2, rhr = latestRhr)
                    }
                }
            }

            // 4. TruSleep (0x2C sequence_data, fileType=0x16, dictId=700013, last 14 days)
            runCatching {
                val sleepBytes = download2cFile(
                    filename = "sequence_data",
                    fileType = 0x16,
                    startSecs = nowSecs - 14L * 86_400L,
                    endSecs = nowSecs,
                    dictId = 700013,
                )
                if (sleepBytes != null && sleepBytes.size >= 32) {
                    val arr = JSONArray(NativeCore.nativeParseTruSleepSequence(sleepBytes))
                    val nights = mutableListOf<SleepSessionRow>()
                    for (i in 0 until arr.length()) {
                        val o = arr.getJSONObject(i)
                        val stArr = o.optJSONArray("stages") ?: JSONArray()
                        val stages = mutableListOf<SleepStagePoint>()
                        for (k in 0 until stArr.length()) {
                            val so = stArr.getJSONObject(k)
                            stages.add(SleepStagePoint(so.getLong("start_secs"), so.getLong("end_secs"), so.getInt("stage")))
                        }
                        nights.add(
                            SleepSessionRow(
                                startSecs = o.getLong("start_secs"),
                                endSecs = o.getLong("end_secs"),
                                bedSecs = if (o.isNull("bed_time_secs")) null else o.optLong("bed_time_secs"),
                                wakeSecs = if (o.isNull("wakeup_time_secs")) null else o.optLong("wakeup_time_secs"),
                                score = if (o.isNull("score")) null else o.optInt("score"),
                                efficiency = if (o.isNull("efficiency")) null else o.optInt("efficiency"),
                                latencyMin = if (o.isNull("latency_min")) null else o.optInt("latency_min"),
                                deepMin = o.optInt("deep_min", 0),
                                lightMin = o.optInt("light_min", 0),
                                remMin = o.optInt("rem_min", 0),
                                awakeMin = o.optInt("awake_min", 0),
                                napMin = o.optInt("nap_min", 0),
                                totalSleepMin = o.optInt("total_sleep_min", 0),
                                avgHr = if (o.isNull("avg_hr")) null else o.optInt("avg_hr"),
                                minHr = if (o.isNull("min_hr")) null else o.optInt("min_hr"),
                                maxHr = if (o.isNull("max_hr")) null else o.optInt("max_hr"),
                                avgSpo2 = if (o.isNull("avg_spo2")) null else o.optInt("avg_spo2"),
                                minSpo2 = if (o.isNull("min_spo2")) null else o.optInt("min_spo2"),
                                maxSpo2 = if (o.isNull("max_spo2")) null else o.optInt("max_spo2"),
                                avgHrv = if (o.isNull("avg_hrv")) null else o.optInt("avg_hrv"),
                                avgBreathRate = if (o.isNull("avg_breath_rate")) null else o.optInt("avg_breath_rate"),
                                rdi = if (o.isNull("rdi")) null else o.optDouble("rdi").toFloat(),
                                wakeCount = if (o.isNull("wake_count")) null else o.optInt("wake_count"),
                                turnoverCount = if (o.isNull("turnover_count")) null else o.optInt("turnover_count"),
                                stages = stages,
                            ),
                        )
                    }
                    gotSleep = nights.size
                    if (nights.isNotEmpty()) listener.onWatchSleepSessions(nights)
                }
            }

            // 5. Continuous Stress (0x2C rrisqi_data.bin, fileType=0x10, last 72h)
            runCatching {
                val stressBytes = download2cFile(
                    filename = "rrisqi_data.bin",
                    fileType = 0x10,
                    startSecs = nowSecs - 72L * 3600L,
                    endSecs = nowSecs,
                    dictId = 0,
                )
                if (stressBytes != null && stressBytes.size >= 48 + 66) {
                    val arr = JSONArray(NativeCore.nativeParseStressBin(stressBytes))
                    val rows = mutableListOf<StressRow>()
                    for (i in 0 until arr.length()) {
                        val o = arr.getJSONObject(i)
                        rows.add(
                            StressRow(
                                startSecs = o.getLong("start_secs"),
                                endSecs = o.getLong("end_secs"),
                                score = o.getInt("score"),
                                level = o.getInt("level"),
                                measureType = o.optInt("measure_type", 0),
                            ),
                        )
                    }
                    gotStress = rows.size
                    if (rows.isNotEmpty()) listener.onWatchStressRecords(rows)
                }
            }

            // 6. Workouts + Optional GPS Trajectories (17/07 + 17/08 + 2C {id}_gps.bin, last 30 days)
            var gotEcg = 0
            runCatching {
                val wReq = NativeCore.nativeBuildWorkoutCountReq(nowSecs - 30L * 86_400L, nowSecs)
                val wPkt = request(0x17, 0x07, wReq, true, false, 4000L)
                val idxArr = JSONArray(NativeCore.nativeParseWorkoutIndicesEx(wPkt.body))
                val workouts = mutableListOf<WorkoutRow>()
                val startI = (idxArr.length() - 12).coerceAtLeast(0)
                for (i in startI until idxArr.length()) {
                    val entry = idxArr.getJSONObject(i)
                    val wn = entry.getInt("index")
                    val hasGps = entry.optBoolean("has_gps", false)
                    val dReq = NativeCore.nativeBuildWorkoutDetailReq(wn)
                    val dp = runCatching { request(0x17, 0x08, dReq, true, false, 3500L) }.getOrNull() ?: continue
                    val jsonStr = NativeCore.nativeParseWorkoutDetail(wn, dp.body)
                    if (jsonStr.isNotEmpty()) {
                        val o = JSONObject(jsonStr)
                        val gpsPts = mutableListOf<GpsPointRow>()
                        if (hasGps) {
                            runCatching {
                                val gBytes = download2cFile("${wn}_gps.bin", 0x11, 0L, 0L, 0)
                                if (gBytes != null && gBytes.size >= 75) {
                                    val gArr = JSONArray(NativeCore.nativeParseGpsBin(gBytes))
                                    for (k in 0 until gArr.length()) {
                                        val gp = gArr.getJSONObject(k)
                                        gpsPts.add(
                                            GpsPointRow(
                                                tsSecs = gp.getLong("ts_secs"),
                                                lat = gp.getDouble("lat"),
                                                lon = gp.getDouble("lon"),
                                                alt = if (gp.isNull("alt")) null else gp.optDouble("alt").toFloat(),
                                                pause = gp.optBoolean("pause", false),
                                            ),
                                        )
                                    }
                                }
                            }
                        }
                        workouts.add(
                            WorkoutRow(
                                startSecs = o.getLong("start_secs"),
                                endSecs = o.getLong("end_secs"),
                                sportType = o.optInt("sport_type", 0),
                                durationSecs = o.optInt("duration_secs", 0),
                                calories = o.optInt("calories", 0),
                                distanceM = o.optInt("distance_m", 0),
                                steps = o.optInt("steps", 0),
                                avgHr = if (o.isNull("avg_hr")) null else o.optInt("avg_hr"),
                                maxHr = if (o.isNull("max_hr")) null else o.optInt("max_hr"),
                                gpsPoints = gpsPts,
                            ),
                        )
                    }
                }
                gotWorkouts = workouts.size
                if (workouts.isNotEmpty()) listener.onWatchWorkouts(workouts)
            }

            // 7. ECG Analysis Waveforms (0x2C ecg_analysis_data.bin, fileType=0x18, last 90 days)
            runCatching {
                val ecgBytes = download2cFile(
                    filename = "ecg_analysis_data.bin",
                    fileType = 0x18,
                    startSecs = nowSecs - 90L * 86_400L,
                    endSecs = nowSecs,
                    dictId = 0,
                )
                if (ecgBytes != null && ecgBytes.size >= 88) {
                    val arr = JSONArray(NativeCore.nativeParseEcgBin(ecgBytes))
                    val ecgs = mutableListOf<EcgRow>()
                    for (i in 0 until arr.length()) {
                        val o = arr.getJSONObject(i)
                        val sArr = o.optJSONArray("samples") ?: JSONArray()
                        val samples = List(sArr.length()) { sArr.getDouble(it).toFloat() }
                        ecgs.add(
                            EcgRow(
                                startMs = o.getLong("start_ms"),
                                endMs = o.getLong("end_ms"),
                                durationSecs = o.optInt("duration_secs", 30),
                                avgHr = o.optInt("avg_hr", 0),
                                arrhythmiaType = o.optInt("arrhythmia_type", 0),
                                arrhythmiaLabel = o.optString("arrhythmia_label", "Sinus Rhythm"),
                                userSymptoms = o.optInt("user_symptoms", 0),
                                appVersion = o.optString("app_version", ""),
                                sampleRateHz = o.optInt("sample_rate_hz", 250),
                                samples = samples,
                            ),
                        )
                    }
                    gotEcg = ecgs.size
                    if (ecgs.isNotEmpty()) listener.onWatchEcgRecords(ecgs)
                }
            }

            // 8. P2P DataDictionarySync (34/01) ping + BP(10002), SkinTemp(400012), HRV(500044), Emotion(500031), Apnea(500002)
            runCatching {
                val nowMs = System.currentTimeMillis()
                val pingBody = NativeCore.nativeBuildP2pPing(p2pSeq.getAndIncrement())
                sendPacket(0x34, 0x01, pingBody, encrypt = true, sliced = true)
                Thread.sleep(250L)
                for (dcls in listOf(10002, 400012, 500044, 500031, 500002)) {
                    val qBody = NativeCore.nativeBuildDictSyncQuery(
                        p2pSeq.getAndIncrement(),
                        dcls,
                        nowMs - 30L * 86_400_000L,
                        nowMs,
                    )
                    sendPacket(0x34, 0x01, qBody, encrypt = true, sliced = true)
                    Thread.sleep(260L)
                }
            }

            val ecgPart = if (gotEcg > 0) " · $gotEcg ECG" else ""
            val summary = "Synced: $gotSleep sleep · $gotArchive HR pts · $gotStress stress · $gotWorkouts workouts$ecgPart"
            Log.i(TAG, summary)
            listener.onWatchSyncFinished(summary)
        }
    }

    private fun download2cFile(
        filename: String,
        fileType: Int,
        startSecs: Long,
        endSecs: Long,
        dictId: Int,
    ): ByteArray? {
        val initReq = NativeCore.nativeBuildFileInitReq(filename, fileType, startSecs, endSecs, dictId)
        val initPkt = request(0x2C, 0x01, initReq, encrypt = true, sliced = false, timeoutMs = 5000L)
        val initInfo = JSONObject(NativeCore.nativeParseFileInitReply(initPkt.body))
        if (!initInfo.optBoolean("ok")) return null
        val fileId = initInfo.optInt("file_id", -1)
        val fileSize = initInfo.optInt("file_size", 0)
        if (fileId < 0 || fileSize <= 0 || fileSize > 2_000_000) return null

        val pReq = NativeCore.nativeBuildFileParamsReq(fileId)
        val pPkt = runCatching { request(0x2C, 0x03, pReq, encrypt = true, sliced = false, timeoutMs = 4000L) }.getOrNull()
        val pInfo = pPkt?.let { JSONObject(NativeCore.nativeParseFileParamsReply(it.body)) }
        val maxBlock = pInfo?.optInt("max_block", 1024)?.coerceIn(128, 4096) ?: 1024
        val noEncrypt = pInfo?.optBoolean("no_encrypt", false) ?: false

        val out = ByteArray(fileSize)
        var off = 0
        try {
            while (off < fileSize && connected.get()) {
                val reqLen = (fileSize - off).coerceAtMost(maxBlock)
                downloadInbox.clear()
                val cReq = NativeCore.nativeBuildFileChunkReq(fileId, off, reqLen, fileType, dictId)
                sendPacket(0x2C, 0x04, cReq, encrypt = !noEncrypt, sliced = false)
                var gotBlock = 0
                val deadline = System.currentTimeMillis() + 6000L
                while (gotBlock < reqLen && System.currentTimeMillis() < deadline && connected.get()) {
                    val pkt = downloadInbox.poll(350L, TimeUnit.MILLISECONDS) ?: continue
                    val meta = JSONObject(NativeCore.nativeParseFileChunkMeta(pkt.body))
                    if (!meta.optBoolean("ok")) continue
                    val boff = meta.optInt("offset", -1)
                    val dOff = meta.optInt("data_offset", 6)
                    val dLen = meta.optInt("data_len", 0)
                    if (boff < 0 || dLen <= 0 || dOff + dLen > pkt.body.size) continue
                    val copyLen = dLen.coerceAtMost(fileSize - boff).coerceAtLeast(0)
                    if (copyLen > 0) {
                        System.arraycopy(pkt.body, dOff, out, boff, copyLen)
                        gotBlock += copyLen
                    }
                }
                if (gotBlock == 0) break
                off += gotBlock
            }
        } finally {
            runCatching {
                sendPacket(0x2C, 0x06, NativeCore.nativeBuildFileDoneReq(fileId), encrypt = true, sliced = false)
            }
        }
        return if (off > 0) out else null
    }

    fun findWatch(start: Boolean) {
        if (!connected.get()) return
        val body = NativeCore.nativeBuildFindWatch(start)
        // Watch D3 uses 0x37/0x01 (hw.unitedevice.finddevice)
        sendPacket(0x37, 0x01, body, encrypt = true, sliced = false)
        listener.onWatchNotice(if (start) "Ringing Watch D3…" else "Stopped Watch ring")
    }

    fun setWatchAutoHr(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x17, NativeCore.nativeBuildSensorToggle(enabled), true, false, 4000L)
            listener.onWatchNotice("Watch 24/7 HR: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setWatchTruSleep(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x16, NativeCore.nativeBuildSensorToggle(enabled), true, false, 4000L)
            listener.onWatchNotice("Watch TruSleep™: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setWatchAutoSpo2(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x24, NativeCore.nativeBuildSensorToggle(enabled), true, false, 4000L)
            listener.onWatchNotice("Watch Auto SpO2: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setWatchAutoSkinTemp(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x2A, NativeCore.nativeBuildSensorToggle(enabled), true, false, 4000L)
            listener.onWatchNotice("Watch Skin Temp: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setWatchAutoStress(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x20, 0x09, NativeCore.nativeBuildSensorToggle(enabled), true, false, 4000L)
            listener.onWatchNotice("Watch Auto Stress: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setWatchHighHrAlert(enabled: Boolean, bpm: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x1D, NativeCore.nativeBuildThresholdAlert(enabled, bpm), true, false, 4000L)
            listener.onWatchNotice("High HR Alert: ${if (enabled) "$bpm BPM" else "OFF"}")
        }
    }

    fun setWatchLowHrAlert(enabled: Boolean, bpm: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x22, NativeCore.nativeBuildThresholdAlert(enabled, bpm), true, false, 4000L)
            listener.onWatchNotice("Low HR Alert: ${if (enabled) "$bpm BPM" else "OFF"}")
        }
    }

    fun setWatchLowSpo2Alert(enabled: Boolean, pct: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x25, NativeCore.nativeBuildThresholdAlert(enabled, pct), true, false, 4000L)
            listener.onWatchNotice("Low SpO2 Alert: ${if (enabled) "$pct%" else "OFF"}")
        }
    }

    fun setWatchStepGoal(goal: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x07, 0x01, NativeCore.nativeBuildStepGoal(goal), true, false, 4000L)
            listener.onWatchNotice("Daily step goal set to $goal")
        }
    }

    fun applyUserProfile(heightCm: Int, weightKg: Int, age: Int, male: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            val body = NativeCore.nativeBuildUserProfile(heightCm, weightKg, age, male)
            request(0x07, 0x02, body, encrypt = true, sliced = false, timeoutMs = 4000L)
            listener.onWatchNotice("Body profile synced to Watch D3")
        }
    }

    fun applyWatchLanguage(locale: String, imperial: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            val body = NativeCore.nativeBuildWatchLanguage(locale, imperial)
            request(0x0C, 0x01, body, encrypt = true, sliced = false, timeoutMs = 5000L)
            listener.onWatchNotice("Watch language set: $locale (${if (imperial) "Imperial" else "Metric"})")
        }
    }

    fun sendNotification(pkg: String, appName: String, title: String, text: String, silent: Boolean = false) {
        if (!connected.get()) return
        val id = notifSeq.incrementAndGet()
        val nowMs = System.currentTimeMillis()
        val body = NativeCore.nativeBuildNotification(
            id, pkg, appName, title, text, silent, nowMs / 1000L, nowMs,
        )
        sendPacket(0x02, 0x01, body, encrypt = true, sliced = true)
    }

    fun fireTouchHaptic(label: String, haptic: String) {
        if (!connected.get()) return
        when (haptic) {
            "tap" -> sendNotification("com.nyades.pulse", "VRChat Touch", label, "Avatar contact", silent = false)
            "double" -> runCallPulse(label, onMs = 210L, gapMs = 190L, repeats = 2)
            "soft" -> runCallPulse(label, onMs = 420L, gapMs = 0L, repeats = 1)
            "strong" -> runCallPulse(label, onMs = 720L, gapMs = 0L, repeats = 1)
            "heartbeat" -> runCallPulse(label, onMs = 170L, gapMs = 130L, repeats = 2)
            else -> sendNotification("com.nyades.pulse", "VRChat Touch", label, "Avatar contact", silent = false)
        }
    }

    private fun runCallPulse(title: String, onMs: Long, gapMs: Long, repeats: Int) {
        for (i in 0 until repeats) {
            if (!connected.get()) break
            val id = notifSeq.incrementAndGet()
            val t0 = System.currentTimeMillis()
            val startTlv = NativeCore.nativeBuildCallState(id, 0x01, title, t0 / 1000L, t0)
            sendPacket(0x02, 0x01, startTlv, encrypt = true, sliced = true)
            Thread.sleep(onMs)
            val t1 = System.currentTimeMillis()
            val stopTlv = NativeCore.nativeBuildCallState(id, 0x0C, "", t1 / 1000L, t1)
            sendPacket(0x02, 0x01, stopTlv, encrypt = true, sliced = false)
            val endTlv = NativeCore.nativeBuildCallState(id, 0x0D, "", t1 / 1000L, t1)
            sendPacket(0x02, 0x01, endTlv, encrypt = true, sliced = false)
            if (i + 1 < repeats && gapMs > 0) Thread.sleep(gapMs)
        }
    }

    fun pushWeather(w: WeatherData) {
        if (!connected.get()) return
        val nowSecs = System.currentTimeMillis() / 1000L
        for (cycle in 0..1) {
            val ts = nowSecs + cycle
            runCatching { request(0x0F, 0x09, byteArrayOf(0x01, 0x01, 0x03), true, false, 4000L) }
            Thread.sleep(400L)
            runCatching { request(0x0F, 0x05, byteArrayOf(0x01, 0x01, 0x00), true, false, 4000L) }
            val cur = NativeCore.nativeBuildWeather(false, w.city, w.tempC, w.lowC, w.highC, w.humidity, w.windKmh, w.wmoCode, ts)
            val fc = NativeCore.nativeBuildWeather(true, w.city, w.tempC, w.lowC, w.highC, w.humidity, w.windKmh, w.wmoCode, ts)
            request(0x0F, 0x01, cur, encrypt = true, sliced = false, timeoutMs = 5000L)
            request(0x0F, 0x08, fc, encrypt = true, sliced = true, timeoutMs = 6000L)
            if (cycle == 0) Thread.sleep(450L)
        }
        listener.onWatchNotice("Weather pushed: ${w.city} ${w.tempC}°C")
    }

    fun pushMusicInfo(artist: String, title: String, playing: Boolean) {
        if (!connected.get()) return
        val body = NativeCore.nativeBuildMusicInfo(artist, title, playing)
        sendPacket(0x25, 0x01, body, encrypt = true, sliced = false)
    }

    fun refreshAlarms() {
        if (!connected.get()) return
        val pkt = request(0x08, 0x03, byteArrayOf(0x01, 0x00), true, false, 4000L)
        val j = JSONObject(NativeCore.nativeParseTelemetry(0x08, 0x03, pkt.body))
        val arr = j.optJSONArray("alarms") ?: return
        val list = mutableListOf<WatchAlarmModel>()
        for (i in 0 until arr.length()) {
            val a = arr.getJSONObject(i)
            list.add(
                WatchAlarmModel(
                    index = a.optInt("index", i + 1),
                    enabled = a.optBoolean("enabled", false),
                    hour = a.optInt("hour", 7),
                    minute = a.optInt("minute", 0),
                    repeat = a.optInt("repeat", 0),
                    name = a.optString("name", ""),
                ),
            )
        }
        listener.onWatchAlarms(list)
    }

    fun saveAlarms(alarms: List<WatchAlarmModel>) {
        if (!connected.get()) return
        val arr = JSONArray()
        for (a in alarms.take(5)) {
            arr.put(
                JSONObject().apply {
                    put("index", a.index)
                    put("enabled", a.enabled)
                    put("hour", a.hour)
                    put("minute", a.minute)
                    put("repeat", a.repeat)
                    put("name", a.name)
                },
            )
        }
        val body = NativeCore.nativeBuildAlarmsTlv(arr.toString())
        request(0x08, 0x01, body, encrypt = true, sliced = false, timeoutMs = 5000L)
        listener.onWatchNotice("Alarms saved to Watch D3")
        refreshAlarms()
    }

    fun refreshFaces() {
        if (!connected.get()) return
        val pkt = request(0x27, 0x02, byteArrayOf(0x01, 0x01, 0x01), true, false, 6000L)
        val j = JSONObject(NativeCore.nativeParseTelemetry(0x27, 0x02, pkt.body))
        var facesJson = j.optJSONArray("faces")?.toString() ?: "[]"
        runCatching {
            val namesPkt = request(0x27, 0x06, byteArrayOf(0x01, 0x01, 0x01), true, false, 5000L)
            facesJson = NativeCore.nativeMergeFaceNames(facesJson, namesPkt.body)
        }
        val arr = JSONArray(facesJson)
        val list = mutableListOf<InstalledFaceModel>()
        for (i in 0 until arr.length()) {
            val f = arr.getJSONObject(i)
            list.add(
                InstalledFaceModel(
                    name = f.optString("name"),
                    version = f.optString("version"),
                    title = f.optString("title").ifBlank { f.optString("name") },
                    active = f.optBoolean("active"),
                    isPhoto = f.optBoolean("is_photo"),
                    replaceable = f.optBoolean("replaceable", false),
                ),
            )
        }
        listener.onWatchFaces(list)
    }

    fun activateOrDeleteFace(face: InstalledFaceModel, delete: Boolean) {
        if (!connected.get()) return
        val op: Byte = if (delete) 0x02 else 0x01
        val nameBytes = face.name.toByteArray()
        val verBytes = face.version.toByteArray()
        val body = ByteArray(2 + nameBytes.size + 2 + verBytes.size + 3)
        var p = 0
        body[p++] = 0x01; body[p++] = nameBytes.size.toByte()
        System.arraycopy(nameBytes, 0, body, p, nameBytes.size); p += nameBytes.size
        body[p++] = 0x02; body[p++] = verBytes.size.toByte()
        System.arraycopy(verBytes, 0, body, p, verBytes.size); p += verBytes.size
        body[p++] = 0x03; body[p++] = 0x01; body[p] = op
        request(0x27, 0x03, body, encrypt = true, sliced = false, timeoutMs = 6000L)
        listener.onWatchNotice(if (delete) "Deleted watch face" else "Activated ${face.title}")
        refreshFaces()
    }

    fun pushStudioPhoto(design: StudioDesign) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        listener.onWatchTransferProgress("Rendering ${design.name}…", 5)
        val bmp = StudioRenderer.renderWatchBitmap(context, design, 408, 480)
        val rgba = StudioRenderer.bitmapToRgbaBytes(bmp)
        bmp.recycle()

        val readReq = byteArrayOf(
            0x01, 0, 0x02, 0, 0x03, 0, 0x04, 0, 0x08, 0, 0x09, 0,
            0x0A, 0, 0x0B, 0, 0x11, 0, 0x12, 0, 0x13, 0,
        )
        val gread = request(0x27, 0x08, readReq, encrypt = true, sliced = false, timeoutMs = 6000L)
        val gInfo = JSONObject(NativeCore.nativeParseTelemetry(0x27, 0x08, gread.body)).optJSONObject("gallery")
        val maxPhotos = gInfo?.optInt("max_photos", 20)?.coerceAtLeast(1) ?: 20
        val option = gInfo?.optInt("option", 1) ?: 1
        val namesArr = gInfo?.optJSONArray("names")
        val names = mutableListOf<String>()
        if (namesArr != null) {
            for (i in 0 until namesArr.length()) names.add(namesArr.getString(i))
        }
        while (names.size >= maxPhotos) names.removeAt(0)
        val photoName = "${System.currentTimeMillis()}.png"
        names.add(photoName)

        listener.onWatchTransferProgress("Encoding RLE…", 12)
        val binData = NativeCore.nativeEncodePhotoBinRgba(408, 480, rgba, option)

        val saveArgs = JSONObject().apply {
            put("names", JSONArray(names))
            put("style", design.clockStyle)
            put("font", 1)
            put("size", 1)
            put("pos", 1)
            put("color", design.clockColor)
            put("widgets", JSONArray(listOf(design.widgetTL, design.widgetTR, design.widgetBL, design.widgetBR)))
        }
        uploadInbox.clear()
        val saveTlv = NativeCore.nativeBuildGallerySave(saveArgs.toString())
        request(0x27, 0x09, saveTlv, encrypt = true, sliced = true, timeoutMs = 8000L)

        val freq = uploadInbox.poll(10, TimeUnit.SECONDS)
            ?: throw IOException("Watch did not request photo upload (28/01)")
        val parsedReq = parseSimpleTlv(freq.body)
        val rname = parsedReq[1]?.let { String(it) } ?: photoName
        val rtype = parsedReq[2]?.firstOrNull()?.toInt()?.and(0xFF) ?: 3
        val ack2801 = buildUploadAck2801(rname, rtype, parsedReq[5])
        sendPacket(0x28, 0x01, ack2801, encrypt = true, sliced = false)

        uploadFile(binData, rname, rtype, "Uploading ${design.name}")
        listener.onWatchTransferProgress("", 0)
        listener.onWatchNotice("Watch face '${design.name}' uploaded!")
        refreshFaces()
    }

    // ── Watch D3 Pro Suite: Music, Apps, .hwt Faces, Raise-to-Wake, DND, Camera, Quick Replies ──

    fun setRaiseToWake(enabled: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x01, 0x09, NativeCore.nativeBuildRaiseToWake(enabled), true, false, 4000L)
            listener.onWatchNotice("Raise Wrist to Wake: ${if (enabled) "ON" else "OFF"}")
        }
    }

    fun setDndSchedule(enabled: Boolean, startHour: Int, startMin: Int, endHour: Int, endMin: Int, cycleMask: Int = 0x7F) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            if (enabled) {
                val body = NativeCore.nativeBuildDndSet(true, startHour, startMin, endHour, endMin, cycleMask)
                request(0x01, 0x0C, body, true, false, 4000L)
                listener.onWatchNotice("Watch DND scheduled %02d:%02d–%02d:%02d".format(startHour, startMin, endHour, endMin))
            } else {
                request(0x01, 0x0B, NativeCore.nativeBuildDndDelete(), true, false, 4000L)
                listener.onWatchNotice("Watch DND schedule cleared")
            }
        }
    }

    fun setCameraRemote(state: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x01, 0x2A, NativeCore.nativeBuildCameraSetup(state), true, false, 4000L)
            val lbl = when (state) {
                0 -> "Camera Shutter Ready"
                1 -> "Camera Active on Watch"
                else -> "Camera Shutter Stopped"
            }
            listener.onWatchNotice(lbl)
        }
    }

    fun queryQuickReplies() {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            val body = NativeCore.nativeBuildQuickRepliesQuery(p2pSeq.getAndIncrement())
            sendPacket(0x34, 0x01, body, encrypt = true, sliced = true)
            listener.onWatchNotice("Requested Quick Replies from Watch D3")
        }
    }

    fun updateQuickReplies(replies: List<String>) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            val arr = JSONArray()
            for (r in replies.filter { it.isNotBlank() }.take(10)) arr.put(r.trim())
            val body = NativeCore.nativeBuildQuickRepliesUpdate(p2pSeq.getAndIncrement(), arr.toString())
            sendPacket(0x34, 0x01, body, encrypt = true, sliced = true)
            listener.onWatchNotice("Saved ${arr.length()} Quick Replies to Watch D3")
        }
    }

    fun refreshMusic() {
        if (!connected.get()) return
        synchronized(syncLock) {
            var frameCount = 1
            var freeMb = 0
            runCatching {
                val infoPkt = request(0x25, 0x04, NativeCore.nativeBuildMusicInfoReq(), true, false, 4500L)
                val info = JSONObject(NativeCore.nativeParseMusicInfoReply(infoPkt.body))
                frameCount = info.optInt("frame_count", 1).coerceIn(1, 200)
                freeMb = info.optInt("free_mb", 0)
            }
            val songs = mutableListOf<WatchSongModel>()
            var endFrame = 65535
            for (frame in 0 until frameCount) {
                if (!connected.get()) break
                val req = NativeCore.nativeBuildMusicListReq(frame, endFrame)
                val p = runCatching { request(0x25, 0x05, req, true, false, 4500L) }.getOrNull() ?: break
                val arr = JSONArray(NativeCore.nativeParseMusicPage(p.body))
                if (arr.length() == 0) break
                val page = mutableListOf<WatchSongModel>()
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    page.add(WatchSongModel(o.optInt("id"), o.optString("title"), o.optString("artist")))
                }
                if (page.size == 2) endFrame = page[1].id
                for (s in page) {
                    if (songs.none { it.id == s.id }) songs.add(s)
                }
            }
            listener.onWatchMusic(freeMb, songs)
        }
    }

    fun uploadMusicMp3(fileName: String, title: String, artist: String, bytes: ByteArray) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        if (bytes.isEmpty()) throw IOException("Empty audio file")
        val safeName = fileName.replace(Regex("[^A-Za-z0-9._ -]"), "_").let {
            if (it.lowercase().endsWith(".mp3")) it else "$it.mp3"
        }
        synchronized(syncLock) {
            uploadInbox.clear()
            uploadFile(
                data = bytes,
                fname = safeName,
                ftype = 2,
                label = "Uploading $title",
                musicTitle = title.ifBlank { safeName.removeSuffix(".mp3") },
                musicArtist = artist.ifBlank { "Nyades Pulse" },
            )
            listener.onWatchTransferProgress("", 0)
            listener.onWatchNotice("Uploaded '$title' to Watch D3!")
        }
        refreshMusic()
    }

    fun deleteMusic(songId: Int) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x25, 0x08, NativeCore.nativeBuildMusicDeleteReq(songId), true, false, 6000L)
            listener.onWatchNotice("Deleted track #$songId from Watch D3")
        }
        refreshMusic()
    }

    fun refreshApps() {
        if (!connected.get()) return
        synchronized(syncLock) {
            var osInfo = ""
            runCatching {
                val p = request(0x2A, 0x06, byteArrayOf(0x01, 0x00), true, false, 4500L)
                osInfo = JSONObject(NativeCore.nativeParseAppParams(p.body)).optString("label", "")
            }
            val apps = mutableListOf<WatchAppModel>()
            runCatching {
                val p = request(0x2A, 0x03, byteArrayOf(0x01, 0x00), true, false, 5000L)
                val arr = JSONArray(NativeCore.nativeParseApps(p.body))
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    apps.add(WatchAppModel(o.optString("package"), o.optString("name"), o.optString("version")))
                }
            }
            listener.onWatchApps(osInfo, apps)
        }
    }

    fun installHapApp(fileName: String, hapBytes: ByteArray) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        if (hapBytes.isEmpty()) throw IOException("Empty .hap package")
        synchronized(syncLock) {
            uploadInbox.clear()
            uploadFile(hapBytes, fileName.ifBlank { "app.hap" }, 6, "Installing $fileName")
            listener.onWatchTransferProgress("", 0)
            listener.onWatchNotice("Installed '$fileName' on Watch D3")
        }
        refreshApps()
    }

    fun uninstallApp(pkg: String) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        synchronized(syncLock) {
            request(0x2A, 0x01, NativeCore.nativeBuildAppUninstallReq(pkg), true, false, 8000L)
            listener.onWatchNotice("Uninstalled $pkg")
        }
        refreshApps()
    }

    fun installHwtFace(hwtBytes: ByteArray, currentFaces: List<InstalledFaceModel>, replaceSlot: Boolean) {
        if (!connected.get()) throw IOException("Connect Watch D3 first")
        // Extract com.huawei.watchface binary from .hwt ZIP (or accept raw binary directly)
        val watchfaceBin = extractWatchfaceFromHwt(hwtBytes)
        if (watchfaceBin.isEmpty()) throw IOException("Invalid .hwt archive (missing com.huawei.watchface)")
        synchronized(syncLock) {
            uploadInbox.clear()
            if (replaceSlot) {
                val target = currentFaces.firstOrNull { it.replaceable }
                    ?: throw IOException("No replaceable Store face slot found — download 1 free watch face first or try Direct upload")
                val nextVer = NativeCore.nativeBumpFaceVersion(target.version)
                    .ifBlank { throw IOException("Cannot bump version '${target.version}'") }
                val nb = target.name.toByteArray()
                val vb = nextVer.toByteArray()
                val prep = byteArrayOf(0x01, nb.size.toByte()) + nb + byteArrayOf(0x02, vb.size.toByte()) + vb + byteArrayOf(0x03, 0x01, 0x01)
                request(0x27, 0x03, prep, encrypt = true, sliced = false, timeoutMs = 8000L)
                val upName = "${target.name}_$nextVer"
                uploadFile(watchfaceBin, upName, 1, "Replacing ${target.title}")
                listener.onWatchTransferProgress("", 0)
                listener.onWatchNotice("Replaced '${target.title}' (${watchfaceBin.size / 1024} KB)")
            } else {
                val randId = 200_000_000 + ((System.currentTimeMillis() and 0x03FF_FFFFL).toInt() % 90_000_000)
                val upName = "${randId}_1.0.0"
                uploadFile(watchfaceBin, upName, 1, "Uploading .hwt face")
                listener.onWatchTransferProgress("", 0)
                listener.onWatchNotice("Uploaded .hwt ($upName) — check Watch faces")
            }
        }
        Thread.sleep(1500L)
        refreshFaces()
    }

    private fun extractWatchfaceFromHwt(bytes: ByteArray): ByteArray {
        if (bytes.size >= 4 && bytes[0] == 0x50.toByte() && bytes[1] == 0x4B.toByte()) {
            ZipInputStream(ByteArrayInputStream(bytes)).use { zis ->
                var entry = zis.nextEntry
                while (entry != null) {
                    val n = entry.name.lowercase()
                    if (!entry.isDirectory && (n == "com.huawei.watchface" || n.endsWith("/com.huawei.watchface") || n.endsWith(".watchface"))) {
                        return zis.readBytes()
                    }
                    entry = zis.nextEntry
                }
            }
            return ByteArray(0)
        }
        return bytes
    }

    private fun buildUploadInfo2802(fname: String, size: Int, ftype: Int): ByteArray {
        fun tlvStr(tag: Int, s: String): ByteArray {
            val b = s.toByteArray(Charsets.UTF_8)
            val lenBytes = if (b.size < 128) byteArrayOf(b.size.toByte())
            else byteArrayOf(((b.size ushr 7) or 0x80).toByte(), (b.size and 0x7F).toByte())
            return byteArrayOf(tag.toByte()) + lenBytes + b
        }
        val sizeField = byteArrayOf(
            0x02, 0x04,
            ((size ushr 24) and 0xFF).toByte(),
            ((size ushr 16) and 0xFF).toByte(),
            ((size ushr 8) and 0xFF).toByte(),
            (size and 0xFF).toByte(),
        )
        var out = tlvStr(1, fname) + sizeField + byteArrayOf(0x03, 0x01, ftype.toByte())
        if (ftype == 1) {
            val idx = fname.indexOf('_')
            val wn = if (idx > 0) fname.substring(0, idx) else fname
            val wv = if (idx > 0 && idx + 1 < fname.length) fname.substring(idx + 1) else "1.0.0"
            out += tlvStr(5, wn) + tlvStr(6, wv)
        }
        return out
    }

    private fun uploadFile(
        data: ByteArray,
        fname: String,
        ftype: Int,
        label: String,
        musicTitle: String? = null,
        musicArtist: String? = null,
    ) {
        val hash = NativeCore.nativeSha256(data)
        val info = buildUploadInfo2802(fname, data.size, ftype)
        sendPacket(0x28, 0x02, info, encrypt = true, sliced = true)
        var fid = 0
        var unit = 200
        var encChunks = true
        val deadline = System.currentTimeMillis() + 180_000L

        while (running.get() && System.currentTimeMillis() < deadline) {
            val pkt = uploadInbox.poll(20, TimeUnit.SECONDS)
                ?: throw IOException("Watch upload stalled")
            if (pkt.sid == 0x25 && pkt.cid == 0x09) {
                val tlv = parseSimpleTlv(pkt.body)
                val idx = readBeInt(tlv[1])
                val ans = NativeCore.nativeBuildMusicMetaReply(
                    idx,
                    musicTitle ?: fname,
                    musicArtist ?: "Nyades Pulse",
                )
                sendPacket(0x25, 0x09, ans, encrypt = true, sliced = false)
                continue
            }
            val tlv = parseSimpleTlv(pkt.body)
            when (pkt.cid) {
                0x02 -> Unit
                0x03 -> {
                    fid = tlv[1]?.firstOrNull()?.toInt()?.and(0xFF) ?: 0
                    val rep = ByteArray(3 + 2 + hash.size)
                    rep[0] = 0x01; rep[1] = 0x01; rep[2] = fid.toByte()
                    rep[3] = 0x03; rep[4] = hash.size.toByte()
                    System.arraycopy(hash, 0, rep, 5, hash.size)
                    sendPacket(0x28, 0x03, rep, encrypt = true, sliced = false)
                }
                0x04 -> {
                    unit = readBeInt(tlv[5]).coerceAtLeast(32)
                    val noEnc = readBeInt(tlv[9]) == 1
                    encChunks = !noEnc
                    val ack = if (noEnc) {
                        okTlv() + byteArrayOf(0x01, 0x01, fid.toByte(), 0x09, 0x01, 0x01)
                    } else {
                        okTlv() + byteArrayOf(0x01, 0x01, fid.toByte())
                    }
                    sendPacket(0x28, 0x04, ack, encrypt = true, sliced = false)
                }
                0x05 -> {
                    val off = readBeInt(tlv[2])
                    val sz = readBeInt(tlv[3])
                    val end = (off + sz).coerceAtMost(data.size)
                    var idx = 0
                    var cursor = off
                    while (cursor < end) {
                        val take = (end - cursor).coerceAtMost(unit)
                        val chunk = ByteArray(6 + take)
                        chunk[0] = fid.toByte()
                        chunk[1] = (idx and 0xFF).toByte()
                        chunk[2] = ((cursor ushr 24) and 0xFF).toByte()
                        chunk[3] = ((cursor ushr 16) and 0xFF).toByte()
                        chunk[4] = ((cursor ushr 8) and 0xFF).toByte()
                        chunk[5] = (cursor and 0xFF).toByte()
                        System.arraycopy(data, cursor, chunk, 6, take)
                        sendPacket(0x28, 0x06, chunk, encrypt = encChunks, sliced = true)
                        cursor += take
                        idx++
                    }
                    val pct = ((end.toLong() * 100L) / data.size.coerceAtLeast(1)).toInt().coerceIn(1, 100)
                    listener.onWatchTransferProgress("$label…", pct)
                }
                0x07 -> {
                    sendPacket(0x28, 0x07, okTlv() + byteArrayOf(0x01, 0x01, fid.toByte()), encrypt = true, sliced = false)
                    // Watch D3 sends 25/09 song metadata query right after 28/07 completes!
                    if (ftype == 2 && musicTitle != null) {
                        val waitEnd = System.currentTimeMillis() + 3500L
                        while (running.get() && System.currentTimeMillis() < waitEnd) {
                            val mp = uploadInbox.poll(400L, TimeUnit.MILLISECONDS) ?: continue
                            if (mp.sid == 0x25 && mp.cid == 0x09) {
                                val mt = parseSimpleTlv(mp.body)
                                val idx = readBeInt(mt[1])
                                val ans = NativeCore.nativeBuildMusicMetaReply(
                                    idx,
                                    musicTitle,
                                    musicArtist ?: "Nyades Pulse",
                                )
                                sendPacket(0x25, 0x09, ans, encrypt = true, sliced = false)
                                Thread.sleep(350L)
                                break
                            }
                        }
                    }
                    return
                }
                0x08 -> throw IOException("Watch rejected upload")
            }
        }
        throw IOException("Upload timed out")
    }

    private fun parseSimpleTlv(data: ByteArray): Map<Int, ByteArray> {
        val out = mutableMapOf<Int, ByteArray>()
        var i = 0
        while (i < data.size) {
            val tag = data[i++].toInt() and 0xFF
            if (i >= data.size) break
            var len = 0
            while (i < data.size) {
                val b = data[i++].toInt() and 0xFF
                len = (len shl 7) or (b and 0x7F)
                if ((b and 0x80) == 0) break
            }
            if (i + len > data.size) break
            out[tag] = data.copyOfRange(i, i + len)
            i += len
        }
        return out
    }

    private fun readBeInt(bytes: ByteArray?): Int {
        if (bytes == null || bytes.isEmpty()) return 0
        var v = 0
        for (b in bytes) v = (v shl 8) or (b.toInt() and 0xFF)
        return v
    }

    private fun buildUploadAck2801(name: String, type: Int, res: ByteArray?): ByteArray {
        val nb = name.toByteArray()
        val extra = if (res != null) byteArrayOf(0x05, res.size.toByte()) + res else ByteArray(0)
        return byteArrayOf(0x01, nb.size.toByte()) + nb + byteArrayOf(0x02, 0x01, type.toByte()) + extra + okTlv()
    }
}
