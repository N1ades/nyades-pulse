package com.nyades.pulse.watch

import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import com.nyades.pulse.NativeCore
import com.nyades.pulse.data.PulseStore
import com.nyades.pulse.studio.StudioDesign
import com.nyades.pulse.studio.StudioRenderer
import com.nyades.pulse.weather.WeatherData
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.TimeZone
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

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
    fun onWatchTelemetry(
        bpm: Int? = null,
        rrMs: List<Int> = emptyList(),
        battery: Int? = null,
        steps: Int? = null,
        calories: Int? = null,
        spo2: Int? = null,
        rhr: Int? = null,
        charging: Boolean? = null,
    )
    fun onWatchAlarms(alarms: List<WatchAlarmModel>)
    fun onWatchFaces(faces: List<InstalledFaceModel>)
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

    private val running = AtomicBoolean(false)
    private val connected = AtomicBoolean(false)
    private val pausedForBridge = AtomicBoolean(false)
    private val notifSeq = AtomicInteger(100)
    private val writeLock = Any()

    private val inbox = LinkedBlockingQueue<DecodedPacket>()
    private val uploadInbox = LinkedBlockingQueue<DecodedPacket>()
    private var readerThread: Thread? = null

    fun isConnected(): Boolean = connected.get()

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

    @SuppressLint("MissingPermission")
    fun connect(mac: String, huaweiId: String, explicitPair: Boolean, liveHr: Boolean, activeRri: Boolean) {
        disconnect()
        pausedForBridge.set(false)
        val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
        if (adapter == null || !adapter.isEnabled) {
            listener.onWatchStatus(false, "Bluetooth is off")
            return
        }
        val cleanMac = mac.trim().uppercase()
        if (cleanMac.isEmpty()) {
            listener.onWatchStatus(false, "Select a paired Huawei Watch first")
            return
        }
        listener.onWatchStatus(false, "Connecting RFCOMM to $cleanMac…")
        try {
            val device: BluetoothDevice = adapter.getRemoteDevice(cleanMac)
            connectedMac = cleanMac
            connectedName = device.name ?: cleanMac
            runCatching { adapter.cancelDiscovery() }
            val sock = device.createRfcommSocketToServiceRecord(HUAWEI_RFCOMM_UUID)
            sock.connect()
            socket = sock
            input = sock.inputStream
            output = sock.outputStream
            parserHandle = NativeCore.nativeParserCreate()
            sessionKey = ByteArray(0)
            inbox.clear()
            uploadInbox.clear()
            running.set(true)

            startReaderThread()
            handshakeAndPostAuth(huaweiId.trim(), explicitPair, liveHr, activeRri)
        } catch (e: Exception) {
            val msg = e.message ?: "RFCOMM connection failed"
            disconnect()
            listener.onWatchStatus(false, msg)
        }
    }

    /** Yields the Bluetooth RFCOMM link cleanly so PcBridgeServer can tunnel raw bytes to Windows PC. */
    fun releaseForBridge() {
        pausedForBridge.set(true)
        disconnect()
        listener.onWatchStatus(false, "Paused — PC Bridge owns Watch RFCOMM")
    }

    fun isPausedForBridge(): Boolean = pausedForBridge.get()

    fun clearBridgePause() {
        pausedForBridge.set(false)
    }

    fun disconnect() {
        running.set(false)
        connected.set(false)
        runCatching { socket?.close() }
        socket = null
        input = null
        output = null
        readerThread?.interrupt()
        readerThread = null
        if (parserHandle != 0L) {
            NativeCore.nativeParserClose(parserHandle)
            parserHandle = 0L
        }
        sessionKey = ByteArray(0)
        inbox.clear()
        uploadInbox.clear()
    }

    private fun startReaderThread() {
        readerThread = Thread({
            val buf = ByteArray(4096)
            while (running.get()) {
                try {
                    val stream = input ?: break
                    val n = stream.read(buf)
                    if (n <= 0) break
                    val chunk = buf.copyOf(n)
                    val jsonStr = NativeCore.nativeParserFeed(parserHandle, chunk, sessionKey, useGcm)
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
                if (!pausedForBridge.get()) {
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
        // Upload channel 0x28 always routed to uploadInbox
        if (pkt.sid == 0x28) {
            uploadInbox.offer(pkt)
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
            0x2705 -> {
                sendPacket(0x27, 0x05, okTlv(), encrypt = true, sliced = false)
            }
            0x0F03, 0x0F04 -> {
                sendPacket(0x0F, pkt.cid, okTlv(), encrypt = true, sliced = false)
            }
            0x3401 -> {
                val j = JSONObject(NativeCore.nativeParseTelemetry(0x34, 0x01, pkt.body))
                if (j.optString("p2p") == "battery") {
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
            }
            0x1A06 -> {
                listener.onWatchNotice("Safety: ignored account-reset prompt (1A/06)")
            }
            else -> inbox.offer(pkt)
        }
    }

    private fun okTlv(): ByteArray = byteArrayOf(0x7F, 0x04, 0x00, 0x01, 0x86.toByte(), 0xA0.toByte())

    fun sendPacket(sid: Int, cid: Int, body: ByteArray, encrypt: Boolean, sliced: Boolean) {
        val frames = NativeCore.nativeBuildFrames(
            sid, cid, body, sessionKey, useGcm, encrypt, sliced, sliceSize,
        )
        if (frames.isEmpty()) throw IOException("Failed to encode LinkLayer frame")
        synchronized(writeLock) {
            val out = output ?: throw IOException("RFCOMM output closed")
            out.write(frames)
            out.flush()
        }
    }

    private fun waitFor(sid: Int, cid: Int, timeoutMs: Long): DecodedPacket {
        val deadline = System.currentTimeMillis() + timeoutMs
        while (running.get() && System.currentTimeMillis() < deadline) {
            val left = (deadline - System.currentTimeMillis()).coerceAtLeast(10L)
            val pkt = inbox.poll(left.coerceAtMost(250L), TimeUnit.MILLISECONDS) ?: continue
            if (pkt.sid == sid && pkt.cid == cid) return pkt
        }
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

    private fun handshakeAndPostAuth(
        huaweiId: String,
        explicitPair: Boolean,
        liveHr: Boolean,
        activeRri: Boolean,
    ) {
        val nowSecs = System.currentTimeMillis() / 1000L
        val tzSecs = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
        val devId = store.getOrCreateDeviceId()

        // 1. 01/01 LinkParams
        listener.onWatchStatus(false, "Negotiating LinkLayer v2…")
        val lpReq = NativeCore.nativeBuildD3PostAuth(0, "", ByteArray(0), nowSecs, tzSecs)
        val lp = request(0x01, 0x01, lpReq, encrypt = false, sliced = false)
        val linkJson = JSONObject(NativeCore.nativeParseLinkInfo(lp.body))
        if (!linkJson.optBoolean("ok")) throw IOException("Malformed LinkParams")
        sliceSize = linkJson.optInt("slice_size", 244)
        authVersion = linkJson.optInt("auth_version", 1)
        encryptMethod = linkJson.optInt("encrypt_method", 0)
        useGcm = linkJson.optBoolean("uses_gcm", true)

        // 2. 01/33 SecurityNeg
        val snBody = NativeCore.nativeBuildSecurityNeg(devId, encryptMethod)
        var route = -1
        for (attempt in 0..1) {
            val sn = request(0x01, 0x33, snBody, encrypt = false, sliced = false)
            route = NativeCore.nativeParseAuthRoute(sn.body)
            if (route == 3 && attempt == 0) continue
            break
        }
        if (route == 4) throw IOException("Watch D3 is locked — unlock watch screen")

        val savedTok = store.getHiChainToken(connectedMac)
        val needsPair = when (route) {
            1 -> true
            2 -> savedTok.isEmpty()
            else -> throw IOException("Watch declined connection route ($route)")
        }

        val derivedKey: ByteArray = if (needsPair) {
            if (!explicitPair) {
                throw IOException("Tap 'Pair Watch' to confirm pairing on Watch D3")
            }
            if (huaweiId.length !in 6..32 || !huaweiId.all { it.isDigit() }) {
                throw IOException("Enter your numeric Huawei ID (6–32 digits) before pairing")
            }
            listener.onWatchStatus(false, "Confirm pairing ✓ on Watch D3 screen…")
            sendPacket(0x01, 0x2C, byteArrayOf(0x01, 0x00), encrypt = false, sliced = false)
            val pinPkt = waitFor(0x01, 0x2C, 60_000L)
            listener.onWatchStatus(false, "Running HiChain ISO pairing…")
            val op1Key = NativeCore.nativeDerivePinKey(authVersion, encryptMethod, pinPkt.body)
            if (op1Key.isEmpty()) throw IOException("Failed to decrypt Watch PIN")
            val tok = runHiChain(1, op1Key, devId)
            store.saveHiChainToken(connectedMac, tok)
            runHiChain(2, tok, devId)
        } else {
            listener.onWatchStatus(false, "Resuming encrypted HiChain session…")
            runHiChain(2, savedTok, devId)
        }
        sessionKey = derivedKey

        // 3. Mandatory D3 Post-Auth sequence (01/07, 01/05, 01/02, 01/03, 01/37, 01/12, 26/01, 1A/05, 01/31)
        listener.onWatchStatus(false, "Verifying Watch D3 session…")
        val vPkt = request(0x01, 0x07, NativeCore.nativeBuildD3PostAuth(1, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val pInfo = JSONObject(NativeCore.nativeParseProductInfo(vPkt.body))
        val model = pInfo.optString("model", connectedName).ifBlank { connectedName }
        val fw = pInfo.optString("firmware", "")

        request(0x01, 0x05, NativeCore.nativeBuildD3PostAuth(2, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val svPkt = request(0x01, 0x02, NativeCore.nativeBuildD3PostAuth(3, "", ByteArray(0), nowSecs, tzSecs), true, false)
        val cmdReq = NativeCore.nativeBuildD3PostAuth(4, "", svPkt.body, nowSecs, tzSecs)
        request(0x01, 0x03, cmdReq, true, true)
        runCatching { request(0x01, 0x37, NativeCore.nativeBuildD3PostAuth(5, "", ByteArray(0), nowSecs, tzSecs), true, false, 4000L) }
        runCatching { request(0x01, 0x12, NativeCore.nativeBuildD3PostAuth(6, "", ByteArray(0), nowSecs, tzSecs), true, false, 4000L) }
        runCatching { request(0x26, 0x01, NativeCore.nativeBuildD3PostAuth(7, "", ByteArray(0), nowSecs, tzSecs), true, false, 4000L) }

        if (huaweiId.length in 6..32 && huaweiId.all { it.isDigit() }) {
            request(0x1A, 0x05, NativeCore.nativeBuildD3PostAuth(8, huaweiId, ByteArray(0), nowSecs, tzSecs), true, false)
        }
        runCatching { request(0x01, 0x31, NativeCore.nativeBuildD3PostAuth(9, "", ByteArray(0), nowSecs, tzSecs), true, false, 4000L) }

        connected.set(true)
        listener.onWatchStatus(true, "Connected · $model", model, fw)

        // Register built-in notification packages + enable push channel (02/08 {01:1})
        runCatching {
            val sw = NativeCore.nativeBuildAppSwitches("")
            sendPacket(0x02, 0x0B, sw, encrypt = true, sliced = true)
            sendPacket(0x02, 0x08, byteArrayOf(0x01, 0x01, 0x01), encrypt = true, sliced = false)
        }

        // Initial health & battery snapshot + start Live HR if enabled
        runCatching { syncHealth() }
        if (liveHr) {
            runCatching { setLiveHr(true, activeRri) }
        }
        runCatching { refreshAlarms() }
        runCatching { refreshFaces() }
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
            val reply = request(0x01, 0x28, nextTlv, encrypt = false, sliced = true, timeoutMs = timeout)
            val stepJson = JSONObject(NativeCore.nativeHiChainStep(handle, reply.body))
            if (!stepJson.optBoolean("ok")) {
                throw IOException(stepJson.optString("error", "HiChain step failed"))
            }
            val data = NativeCore.hexToBytes(stepJson.getString("data_hex"))
            if (stepJson.optBoolean("done")) {
                return data
            }
            nextTlv = data
            step++
        }
        throw IOException("HiChain op=$op did not complete")
    }

    fun setLiveHr(enable: Boolean, activeRri: Boolean) {
        if (!connected.get()) return
        val body = when {
            !enable -> byteArrayOf(0x01, 0x01, 0x02) // Close live HR
            activeRri -> byteArrayOf(0x01, 0x01, 0x03) // Active RRI/HRV (19/05)
            else -> byteArrayOf(0x01, 0x01, 0x01, 0x02, 0x01, 0x02) // Silent continuous BPM (19/03)
        }
        sendPacket(0x19, 0x01, body, encrypt = true, sliced = false)
    }

    fun syncTime() {
        if (!connected.get()) return
        val nowSecs = System.currentTimeMillis() / 1000L
        val tzSecs = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 1000
        val body = NativeCore.nativeBuildD3PostAuth(2, "", ByteArray(0), nowSecs, tzSecs)
        request(0x01, 0x05, body, encrypt = true, sliced = false, timeoutMs = 5000L)
        listener.onWatchNotice("Watch time synced")
    }

    fun syncHealth() {
        if (!connected.get()) return
        runCatching {
            val bp = request(0x01, 0x08, byteArrayOf(0x01, 0x00), true, false, 4000L)
            val bj = JSONObject(NativeCore.nativeParseTelemetry(0x01, 0x08, bp.body))
            val bat = if (bj.isNull("battery")) null else bj.optInt("battery", -1).takeIf { it in 0..100 }
            if (bat != null) listener.onWatchTelemetry(battery = bat)
        }
        runCatching {
            val fp = request(0x07, 0x03, byteArrayOf(0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x04, 0x00), true, false, 5000L)
            val fj = JSONObject(NativeCore.nativeParseTelemetry(0x07, 0x03, fp.body))
            val steps = if (fj.isNull("steps")) null else fj.optInt("steps")
            val cal = if (fj.isNull("calories")) null else fj.optInt("calories")
            if (steps != null || cal != null) listener.onWatchTelemetry(steps = steps, calories = cal)
        }
        runCatching {
            val sp = request(0x07, 0x0B, byteArrayOf(0x01, 0x00), true, false, 5000L)
            val sj = JSONObject(NativeCore.nativeParseTelemetry(0x07, 0x0B, sp.body))
            val spo2 = if (sj.isNull("spo2")) null else sj.optInt("spo2")
            val rhr = if (sj.isNull("rhr")) null else sj.optInt("rhr")
            if (spo2 != null || rhr != null) listener.onWatchTelemetry(spo2 = spo2, rhr = rhr)
        }
    }

    fun findWatch(start: Boolean) {
        if (!connected.get()) return
        val body = NativeCore.nativeBuildFindWatch(start)
        sendPacket(0x09, 0x03, body, encrypt = true, sliced = false)
        listener.onWatchNotice(if (start) "Ringing Watch D3…" else "Stopped Watch ring")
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

    /** Executes one of the 5 per-zone VRChat haptic patterns on Watch D3. */
    fun fireTouchHaptic(label: String, haptic: String) {
        if (!connected.get()) return
        when (haptic) {
            "tap" -> {
                sendNotification("com.nyades.pulse", "VRChat Touch", label, "Avatar contact", silent = false)
            }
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
        val pkt = request(0x08, 0x01, byteArrayOf(0x81.toByte(), 0x00), true, false, 5000L)
        val j = JSONObject(NativeCore.nativeParseTelemetry(0x08, 0x01, pkt.body))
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
        request(0x08, 0x03, body, encrypt = true, sliced = true, timeoutMs = 6000L)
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

        // 1. Read Watch Gallery (27/08)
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

        // 2. Encode BGR24/BGRA32 RLE .bin in Rust
        listener.onWatchTransferProgress("Encoding RLE…", 12)
        val binData = NativeCore.nativeEncodePhotoBinRgba(408, 480, rgba, option)

        // 3. Save Gallery layout (27/09)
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

        // 4. Wait for Watch 28/01 file request & ACK
        val freq = uploadInbox.poll(10, TimeUnit.SECONDS)
            ?: throw IOException("Watch did not request photo upload (28/01)")
        val parsedReq = parseSimpleTlv(freq.body)
        val rname = parsedReq[1]?.let { String(it) } ?: photoName
        val rtype = parsedReq[2]?.firstOrNull()?.toInt()?.and(0xFF) ?: 3
        val ack2801 = buildUploadAck2801(rname, rtype, parsedReq[5])
        sendPacket(0x28, 0x01, ack2801, encrypt = true, sliced = false)

        // 5. Run 28/02..28/07 chunked upload
        uploadFile(binData, rname, rtype, "Uploading ${design.name}")
        listener.onWatchTransferProgress("", 0)
        listener.onWatchNotice("Watch face '${design.name}' uploaded!")
        refreshFaces()
    }

    private fun uploadFile(data: ByteArray, fname: String, ftype: Int, label: String) {
        val hash = NativeCore.nativeSha256(data)
        val fnameBytes = fname.toByteArray()
        val info = ByteArray(2 + fnameBytes.size + 6 + 3)
        var p = 0
        info[p++] = 0x01; info[p++] = fnameBytes.size.toByte()
        System.arraycopy(fnameBytes, 0, info, p, fnameBytes.size); p += fnameBytes.size
        info[p++] = 0x02; info[p++] = 0x04
        info[p++] = ((data.size ushr 24) and 0xFF).toByte()
        info[p++] = ((data.size ushr 16) and 0xFF).toByte()
        info[p++] = ((data.size ushr 8) and 0xFF).toByte()
        info[p++] = (data.size and 0xFF).toByte()
        info[p++] = 0x03; info[p++] = 0x01; info[p] = ftype.toByte()

        sendPacket(0x28, 0x02, info, encrypt = true, sliced = true)
        var fid = 0
        var unit = 200
        var encChunks = true
        val deadline = System.currentTimeMillis() + 120_000L

        while (running.get() && System.currentTimeMillis() < deadline) {
            val pkt = uploadInbox.poll(15, TimeUnit.SECONDS)
                ?: throw IOException("Watch upload stalled")
            val tlv = parseSimpleTlv(pkt.body)
            when (pkt.cid) {
                0x02 -> Unit // 28/02 ACK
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
