package com.nyades.pulse

object ByteCodec {
    fun hexToBytes(hex: String): ByteArray {
        val clean = hex.trim()
        if (clean.length % 2 != 0 || clean.isEmpty()) return ByteArray(0)
        val out = ByteArray(clean.length / 2)
        for (i in out.indices) {
            val hi = Character.digit(clean[i * 2], 16)
            val lo = Character.digit(clean[i * 2 + 1], 16)
            if (hi < 0 || lo < 0) return ByteArray(0)
            out[i] = ((hi shl 4) or lo).toByte()
        }
        return out
    }

    fun bytesToHex(bytes: ByteArray): String {
        val chars = "0123456789ABCDEF"
        val sb = StringBuilder(bytes.size * 2)
        for (b in bytes) {
            val v = b.toInt() and 0xFF
            sb.append(chars[v ushr 4])
            sb.append(chars[v and 0x0F])
        }
        return sb.toString()
    }

    fun rrListToBeBytes(rr: List<Int>): ByteArray {
        val out = ByteArray(rr.size * 2)
        for (i in rr.indices) {
            val v = rr[i].coerceIn(0, 65535)
            out[i * 2] = ((v ushr 8) and 0xFF).toByte()
            out[i * 2 + 1] = (v and 0xFF).toByte()
        }
        return out
    }
}

object NativeCore {
    init {
        System.loadLibrary("nyades_pulse_android")
    }

    // Version & utility
    external fun nativeVersion(): String
    external fun nativeSha256(data: ByteArray): ByteArray
    external fun nativeRandomHex(nBytes: Int): String

    // NPB1 Encrypted PC Bridge server
    external fun nativeBridgeAcceptHello(pin: String, clientHello: ByteArray): String
    external fun nativeBridgeVerifyAuth(handle: Long, clientAuth: ByteArray): Int
    external fun nativeBridgeEncryptS2C(handle: Long, msgType: Int, payload: ByteArray): ByteArray
    external fun nativeBridgeDecryptC2S(handle: Long, ciphertext: ByteArray): ByteArray
    external fun nativeBridgeClose(handle: Long)
    external fun nativeBridgeBuildReady(macHex: String, mode: Int, watchName: String): ByteArray
    external fun nativeBridgeBuildBleSample(
        bpm: Int,
        contactLost: Boolean,
        battery: Int,
        rrMsBytes: ByteArray,
    ): ByteArray

    // Huawei LinkLayer v2 & HiChain
    external fun nativeParserCreate(): Long
    external fun nativeParserClose(handle: Long)
    external fun nativeParserFeed(
        handle: Long,
        chunk: ByteArray,
        sessionKey: ByteArray,
        useGcm: Boolean,
    ): String

    external fun nativeBuildFrames(
        sid: Int,
        cid: Int,
        rawBody: ByteArray,
        sessionKey: ByteArray,
        useGcm: Boolean,
        encrypt: Boolean,
        sliced: Boolean,
        sliceSize: Int,
    ): ByteArray

    external fun nativeParseLinkInfo(body: ByteArray): String
    external fun nativeBuildSecurityNeg(devId: String, encryptMethod: Int): ByteArray
    external fun nativeParseAuthRoute(body: ByteArray): Int
    external fun nativeDerivePinKey(authVersion: Int, encryptMethod: Int, pinBody: ByteArray): ByteArray
    external fun nativeHiChainStart(op: Int, key: ByteArray, devId: String, reqId: Long): String
    external fun nativeHiChainStep(handle: Long, replyBody: ByteArray): String

    // Watch D3 protocol builders & telemetry parsers
    external fun nativeBuildD3PostAuth(
        step: Int,
        argStr: String,
        argBytes: ByteArray,
        nowSecs: Long,
        tzSecs: Int,
    ): ByteArray

    external fun nativeParseProductInfo(body: ByteArray): String
    external fun nativeCheckBinding(body: ByteArray): Int
    external fun nativeBuildNotification(
        id: Int,
        pkg: String,
        appName: String,
        title: String,
        text: String,
        silent: Boolean,
        unixSecs: Long,
        unixMs: Long,
    ): ByteArray

    external fun nativeBuildCallState(
        id: Int,
        msgType: Int,
        title: String,
        unixSecs: Long,
        unixMs: Long,
    ): ByteArray

    external fun nativeBuildAppSwitches(extraPkg: String): ByteArray
    external fun nativeBuildFindWatch(start: Boolean): ByteArray
    external fun nativeBuildWeather(
        isForecast: Boolean,
        city: String,
        tempC: Int,
        lowC: Int,
        highC: Int,
        humidity: Int,
        windKmh: Int,
        wmoCode: Int,
        nowSecs: Long,
    ): ByteArray

    external fun nativeBuildMusicInfo(artist: String, title: String, playing: Boolean): ByteArray
    external fun nativeParseTelemetry(sid: Int, cid: Int, body: ByteArray): String
    external fun nativeBuildAlarmsTlv(alarmsJson: String): ByteArray
    external fun nativeMergeFaceNames(facesJson: String, namesBody: ByteArray): String
    external fun nativeEncodePhotoBinRgba(
        width: Int,
        height: Int,
        rgba: ByteArray,
        option: Int,
    ): ByteArray

    external fun nativeBuildGallerySave(argsJson: String): ByteArray

    // BLE 0x2A37, HR/HRV/HeartSpike, Gestures, VRChat OSC & Touch Receiver
    external fun nativeParseBleHr(data: ByteArray): String
    external fun nativeHrIngest(bpm: Int, rrBeBytes: ByteArray, smoothPct: Int): String
    external fun nativeHrSnapshot(): String
    external fun nativeHrReset()
    external fun nativeGestureIngest(
        ax: Short,
        ay: Short,
        az: Short,
        gx: Short,
        gy: Short,
        gz: Short,
        gyroRes: Double,
        utcMs: Long,
        sensitivityPct: Int,
    ): Int

    external fun nativeOscTick(inputJson: String): String
    external fun nativeOscSendBool(host: String, port: Int, addr: String, value: Boolean): Boolean
    external fun nativeTouchPoll(configJson: String): String
    external fun nativeTouchStop()

    fun hexToBytes(hex: String): ByteArray = ByteCodec.hexToBytes(hex)
    fun bytesToHex(bytes: ByteArray): String = ByteCodec.bytesToHex(bytes)
    fun rrListToBeBytes(rr: List<Int>): ByteArray = ByteCodec.rrListToBeBytes(rr)
}
