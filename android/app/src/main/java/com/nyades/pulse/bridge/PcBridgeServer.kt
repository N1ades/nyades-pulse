package com.nyades.pulse.bridge

import android.annotation.SuppressLint
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothSocket
import android.content.Context
import android.os.Build
import com.nyades.pulse.NativeCore
import com.nyades.pulse.watch.HuaweiWatchClient
import org.json.JSONObject
import java.io.DataInputStream
import java.io.IOException
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Encrypted NPB1 PC Bridge server (TCP 39471 + UDP 39472 LAN discovery beacon).
 * Lets Windows desktop Nyades Pulse connect transparently to Watch D3 RFCOMM or BLE 0x180D
 * through this Android phone over Wi-Fi LAN or USB `adb forward tcp:39471 tcp:39471`.
 */
class PcBridgeServer(
    private val context: Context,
    private val getPin: () -> String,
    private val getPort: () -> Int,
    private val getMode: () -> String, // "huawei" | "ble"
    private val getWatchMac: () -> String,
    private val getWatchName: () -> String,
    private val getSessionCred: () -> Pair<String, String>?,
    private val onAcquireRfcomm: () -> Unit,
    private val onReleaseRfcomm: () -> Unit,
    private val onBridgeState: (running: Boolean, clientIp: String?, status: String) -> Unit,
) {
    companion object {
        const val DISCOVERY_PORT = 39472
        const val MSG_RFCOMM_DATA = 0x01
        const val MSG_PING = 0x02
        const val MSG_PONG = 0x03
        const val MSG_BLE_SAMPLE = 0x04
        const val MSG_ERROR = 0x05
        const val MSG_CLOSE = 0x06
        const val MSG_READY = 0x07
        const val MSG_SESSION_CRED = 0x08
    }

    private val running = AtomicBoolean(false)
    private var serverSocket: ServerSocket? = null
    private var acceptThread: Thread? = null
    private var beaconThread: Thread? = null

    @Volatile
    private var activeClientSocket: Socket? = null
    @Volatile
    private var activeBridgeHandle: Long = 0L
    @Volatile
    private var activeClientOut: OutputStream? = null
    @Volatile
    private var activeClientMode: Int = 0
    @Volatile
    private var rfcommYieldedToPhone: Boolean = false
    @Volatile
    private var temporaryPauseUntilMs: Long = 0L
    private val txLock = Any()
    private val clientLock = Any()

    fun isRunning(): Boolean = running.get()
    fun hasActiveClient(): Boolean = activeClientSocket?.let { !it.isClosed } ?: false
    fun isYieldedToPhone(): Boolean = rfcommYieldedToPhone

    /** Cleanly disconnects the active PC client and pauses PC RFCOMM takeovers so the phone can own Watch D3. */
    fun pauseForPhone(temporaryMs: Long = 0L) {
        if (temporaryMs > 0L) {
            temporaryPauseUntilMs = System.currentTimeMillis() + temporaryMs
        } else {
            rfcommYieldedToPhone = true
            temporaryPauseUntilMs = 0L
        }
        runCatching { activeClientSocket?.close() }
        if (running.get()) {
            onBridgeState(
                true,
                null,
                if (temporaryMs > 0L) "Paused briefly for phone sync…" else "Paused (Watch active on Phone)",
            )
        }
    }

    /** Allows Windows PC to resume Watch D3 RFCOMM tunnel immediately. */
    fun resumeFromPhone() {
        rfcommYieldedToPhone = false
        temporaryPauseUntilMs = 0L
        if (running.get()) {
            onBridgeState(true, null, "Listening on :${getPort()}")
        }
    }

    fun start() {
        if (running.getAndSet(true)) return
        val port = getPort()
        acceptThread = Thread({
            try {
                val srv = ServerSocket(port)
                srv.reuseAddress = true
                serverSocket = srv
                onBridgeState(true, null, "Listening on :$port")
                while (running.get()) {
                    val client = try {
                        srv.accept()
                    } catch (_: IOException) {
                        break
                    }
                    // Preempt any stale half-open PC connection immediately so instant reconnect works
                    runCatching { activeClientSocket?.close() }
                    Thread({
                        synchronized(clientLock) {
                            handleClient(client)
                        }
                    }, "npb1-client").apply {
                        isDaemon = true
                        start()
                    }
                }
            } catch (e: Exception) {
                if (running.get()) {
                    onBridgeState(false, null, "Bridge bind error: ${e.message}")
                }
            } finally {
                running.set(false)
                runCatching { serverSocket?.close() }
                serverSocket = null
                onBridgeState(false, null, "Bridge stopped")
            }
        }, "npb1-bridge-accept").apply {
            isDaemon = true
            start()
        }

        beaconThread = Thread({
            var sock: DatagramSocket? = null
            try {
                sock = DatagramSocket().apply { broadcast = true }
                val bcast = InetAddress.getByName("255.255.255.255")
                while (running.get()) {
                    val modeStr = if (getMode() == "ble") "ble" else "rfcomm"
                    // Privacy: never broadcast raw Bluetooth MAC on LAN UDP beacon
                    val payload = JSONObject().apply {
                        put("proto", "NPB1")
                        put("phone", "${Build.MANUFACTURER} ${Build.MODEL}".trim())
                        put("port", getPort())
                        put("watch", getWatchName().ifBlank { "Huawei Watch" })
                        put("mode", modeStr)
                    }.toString().toByteArray(Charsets.UTF_8)
                    runCatching {
                        sock.send(DatagramPacket(payload, payload.size, bcast, DISCOVERY_PORT))
                    }
                    Thread.sleep(2000L)
                }
            } catch (_: InterruptedException) {
            } catch (_: Exception) {
            } finally {
                runCatching { sock?.close() }
            }
        }, "npb1-beacon").apply {
            isDaemon = true
            start()
        }
    }

    fun stop() {
        running.set(false)
        runCatching { activeClientSocket?.close() }
        runCatching { serverSocket?.close() }
        acceptThread?.interrupt()
        beaconThread?.interrupt()
        serverSocket = null
        activeClientSocket = null
    }

    /** Relays a live BLE 0x180D sample to a connected Windows PC in BLE Bridge mode (`req_mode == 2`). */
    fun forwardBleSample(bpm: Int, contactLost: Boolean, battery: Int?, rrMs: List<Int>) {
        val h = activeBridgeHandle
        val out = activeClientOut
        if (h == 0L || out == null || activeClientMode != 2) return
        val rrBytes = NativeCore.rrListToBeBytes(rrMs)
        val payload = NativeCore.nativeBridgeBuildBleSample(bpm, contactLost, battery ?: -1, rrBytes)
        sendEncryptedFrame(h, out, MSG_BLE_SAMPLE, payload)
    }

    private fun sendEncryptedFrame(handle: Long, out: OutputStream, msgType: Int, payload: ByteArray): Boolean {
        return synchronized(txLock) {
            try {
                val wire = NativeCore.nativeBridgeEncryptS2C(handle, msgType, payload)
                if (wire.isEmpty()) return@synchronized false
                out.write(wire)
                out.flush()
                true
            } catch (_: Exception) {
                false
            }
        }
    }

    @SuppressLint("MissingPermission")
    private fun handleClient(client: Socket) {
        val peerIp = client.inetAddress?.hostAddress ?: "PC"
        client.tcpNoDelay = true
        client.soTimeout = 15_000
        activeClientSocket = client
        var bridgeHandle = 0L
        var rfcommSock: BluetoothSocket? = null
        var acquiredRfcomm = false
        var pumpThread: Thread? = null

        try {
            val din = DataInputStream(client.getInputStream())
            val out = client.getOutputStream()

            // 1. Read 20-byte ClientHello
            val clientHello = ByteArray(20)
            din.readFully(clientHello)
            val accJson = JSONObject(NativeCore.nativeBridgeAcceptHello(getPin(), clientHello))
            if (!accJson.optBoolean("ok")) {
                throw IOException(accJson.optString("error", "Invalid NPB1 hello"))
            }
            bridgeHandle = accJson.getLong("handle")
            val serverHello = NativeCore.hexToBytes(accJson.getString("server_hello_hex"))
            out.write(serverHello)
            out.flush()

            // 2. Read 33-byte ClientAuth (HMAC[32] || req_mode[1])
            val clientAuth = ByteArray(33)
            din.readFully(clientAuth)
            val reqMode = NativeCore.nativeBridgeVerifyAuth(bridgeHandle, clientAuth)
            if (reqMode < 1) {
                throw IOException("PIN rejected from $peerIp")
            }

            client.soTimeout = 45_000
            activeBridgeHandle = bridgeHandle
            activeClientOut = out
            activeClientMode = reqMode

            if (reqMode == 1) {
                // Respect explicit Phone ownership or active quick phone sync so PC & Phone never fight over RFCOMM!
                if (rfcommYieldedToPhone || System.currentTimeMillis() < temporaryPauseUntilMs) {
                    val msg = if (rfcommYieldedToPhone) {
                        "Watch is active on Phone — tap Resume PC Bridge on phone"
                    } else {
                        "Phone is syncing Watch health — retrying in a moment"
                    }
                    sendEncryptedFrame(bridgeHandle, out, MSG_ERROR, msg.toByteArray())
                    throw IOException(msg)
                }
                // RFCOMM tunnel mode: pause standalone watch client so Watch RFCOMM has 1 exclusive owner
                val mac = getWatchMac().trim().uppercase()
                if (mac.isEmpty()) {
                    sendEncryptedFrame(bridgeHandle, out, MSG_ERROR, "Select a Huawei Watch in the phone app first".toByteArray())
                    throw IOException("No Watch selected on phone")
                }
                onBridgeState(true, peerIp, "Handing Watch RFCOMM to PC ($peerIp)…")
                onAcquireRfcomm()
                acquiredRfcomm = true
                Thread.sleep(350L)

                val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
                    ?: throw IOException("Bluetooth unavailable")
                runCatching { adapter.cancelDiscovery() }
                val dev = adapter.getRemoteDevice(mac)
                val sock = dev.createRfcommSocketToServiceRecord(HuaweiWatchClient.HUAWEI_RFCOMM_UUID)
                sock.connect()
                rfcommSock = sock
                Thread.sleep(150L)

                // Share the phone's paired HiChain session (device_id + token) over our AES-256-GCM
                // tunnel so Windows PC resumes silently via op=2 without kicking off the phone!
                val cred = getSessionCred()
                if (cred != null && cred.first.length == 32 && cred.second.isNotEmpty()) {
                    val credJson = JSONObject().apply {
                        put("device_id", cred.first)
                        put("token", cred.second)
                    }.toString().toByteArray(Charsets.UTF_8)
                    sendEncryptedFrame(bridgeHandle, out, MSG_SESSION_CRED, credJson)
                }

                val readyPayload = NativeCore.nativeBridgeBuildReady(mac, 1, getWatchName().ifBlank { dev.name ?: mac })
                sendEncryptedFrame(bridgeHandle, out, MSG_READY, readyPayload)
                onBridgeState(true, peerIp, "PC Connected ($peerIp) · RFCOMM Tunnel Active")

                // Watch RFCOMM -> PC encrypted pump thread
                val rfIn = sock.inputStream
                val rfOut = sock.outputStream
                pumpThread = Thread({
                    val buf = ByteArray(4096)
                    while (running.get() && !client.isClosed) {
                        try {
                            val n = rfIn.read(buf)
                            if (n <= 0) break
                            if (!sendEncryptedFrame(bridgeHandle, out, MSG_RFCOMM_DATA, buf.copyOf(n))) break
                        } catch (_: Exception) {
                            break
                        }
                    }
                    runCatching { client.close() }
                }, "npb1-rfcomm-to-pc").apply {
                    isDaemon = true
                    start()
                }

                // PC -> Watch RFCOMM loop
                while (running.get() && !client.isClosed) {
                    val ctLen = din.readInt()
                    if (ctLen <= 16 || ctLen > 65536) break
                    val ct = ByteArray(ctLen)
                    din.readFully(ct)
                    val plain = NativeCore.nativeBridgeDecryptC2S(bridgeHandle, ct)
                    if (plain.isEmpty()) break
                    when (plain[0].toInt() and 0xFF) {
                        MSG_RFCOMM_DATA -> {
                            rfOut.write(plain, 1, plain.size - 1)
                            rfOut.flush()
                        }
                        MSG_PING -> sendEncryptedFrame(bridgeHandle, out, MSG_PONG, ByteArray(0))
                        MSG_CLOSE -> break
                    }
                }
            } else {
                // BLE Telemetry Bridge mode (reqMode == 2)
                val readyPayload = NativeCore.nativeBridgeBuildReady("000000000000", 2, getWatchName().ifBlank { "BLE Sensor" })
                sendEncryptedFrame(bridgeHandle, out, MSG_READY, readyPayload)
                onBridgeState(true, peerIp, "PC Connected ($peerIp) · BLE Telemetry Relay")

                while (running.get() && !client.isClosed) {
                    val ctLen = din.readInt()
                    if (ctLen <= 16 || ctLen > 65536) break
                    val ct = ByteArray(ctLen)
                    din.readFully(ct)
                    val plain = NativeCore.nativeBridgeDecryptC2S(bridgeHandle, ct)
                    if (plain.isEmpty()) break
                    when (plain[0].toInt() and 0xFF) {
                        MSG_PING -> sendEncryptedFrame(bridgeHandle, out, MSG_PONG, ByteArray(0))
                        MSG_CLOSE -> break
                    }
                }
            }
        } catch (e: Exception) {
            onBridgeState(running.get(), null, "Bridge: ${e.message ?: "PC disconnected"}")
        } finally {
            activeClientMode = 0
            activeBridgeHandle = 0L
            activeClientOut = null
            activeClientSocket = null
            runCatching { rfcommSock?.close() }
            runCatching { client.close() }
            pumpThread?.interrupt()
            if (bridgeHandle != 0L) {
                NativeCore.nativeBridgeClose(bridgeHandle)
            }
            if (acquiredRfcomm) {
                onReleaseRfcomm()
            }
            if (running.get()) {
                val status = when {
                    rfcommYieldedToPhone -> "Paused (Watch active on Phone)"
                    System.currentTimeMillis() < temporaryPauseUntilMs -> "Paused briefly for phone sync…"
                    else -> "Listening on :${getPort()}"
                }
                onBridgeState(true, null, status)
            }
        }
    }

    fun getLocalWifiIp(): String {
        return runCatching {
            val ifaces = NetworkInterface.getNetworkInterfaces() ?: return "127.0.0.1"
            var fallback: String? = null
            for (ni in ifaces) {
                if (!ni.isUp || ni.isLoopback) continue
                val n = ni.name.lowercase()
                val isCellularOrTunnel = n.startsWith("rmnet") || n.startsWith("ccmni") || n.startsWith("tun") || n.startsWith("pdp")
                val isLan = n.startsWith("wlan") || n.startsWith("eth") || n.startsWith("ap") || n.startsWith("swlan")
                val addrs = ni.inetAddresses
                for (a in addrs) {
                    if (a is Inet4Address && !a.isLoopbackAddress) {
                        val ip = a.hostAddress ?: continue
                        val privateLan = ip.startsWith("192.168.") || ip.startsWith("10.") || ip.startsWith("172.")
                        if (!privateLan) continue
                        if (isLan) return ip
                        if (!isCellularOrTunnel && fallback == null) {
                            fallback = ip
                        }
                    }
                }
            }
            fallback ?: "127.0.0.1"
        }.getOrDefault("127.0.0.1")
    }
}
