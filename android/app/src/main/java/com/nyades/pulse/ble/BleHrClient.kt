package com.nyades.pulse.ble

import android.annotation.SuppressLint
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Build
import android.os.ParcelUuid
import com.nyades.pulse.NativeCore
import org.json.JSONObject
import java.util.UUID

data class BleHrDevice(
    val name: String,
    val address: String,
    val rssi: Int,
)

interface BleHrListener {
    fun onBleScanResults(devices: List<BleHrDevice>)
    fun onBleStatus(connected: Boolean, status: String, deviceName: String = "")
    fun onBleSample(bpm: Int, rrMs: List<Int>, contactLost: Boolean, battery: Int?)
}

class BleHrClient(
    private val context: Context,
    private val listener: BleHrListener,
) {
    companion object {
        val UUID_HR_SERVICE: UUID = UUID.fromString("0000180d-0000-1000-8000-00805f9b34fb")
        val UUID_HR_MEASUREMENT: UUID = UUID.fromString("00002a37-0000-1000-8000-00805f9b34fb")
        val UUID_BATTERY_SERVICE: UUID = UUID.fromString("0000180f-0000-1000-8000-00805f9b34fb")
        val UUID_BATTERY_LEVEL: UUID = UUID.fromString("00002a19-0000-1000-8000-00805f9b34fb")
        val UUID_CCCD: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    }

    private var gatt: BluetoothGatt? = null
    private var scanCallback: ScanCallback? = null
    private val found = LinkedHashMap<String, BleHrDevice>()
    private var lastBattery: Int? = null
    private var connected = false
    private var activeAddress: String = ""
    private var activeName: String = ""

    fun isConnected(): Boolean = connected
    fun currentAddress(): String = activeAddress
    fun currentName(): String = activeName

    @SuppressLint("MissingPermission")
    fun startScan() {
        stopScan()
        val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
        val scanner = adapter?.bluetoothLeScanner
        if (scanner == null) {
            listener.onBleStatus(false, "BLE scanner unavailable")
            return
        }
        found.clear()
        val filter = ScanFilter.Builder().setServiceUuid(ParcelUuid(UUID_HR_SERVICE)).build()
        val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        val cb = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                val dev = result.device ?: return
                val addr = dev.address ?: return
                val name = dev.name ?: result.scanRecord?.deviceName ?: "BLE HR ($addr)"
                found[addr] = BleHrDevice(name = name, address = addr, rssi = result.rssi)
                listener.onBleScanResults(found.values.sortedByDescending { it.rssi })
            }
        }
        scanCallback = cb
        runCatching { scanner.startScan(listOf(filter), settings, cb) }
        listener.onBleStatus(connected, "Scanning BLE 0x180D heart-rate sensors…", activeName)
    }

    @SuppressLint("MissingPermission")
    fun stopScan() {
        val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
        scanCallback?.let { cb ->
            runCatching { adapter?.bluetoothLeScanner?.stopScan(cb) }
        }
        scanCallback = null
    }

    @SuppressLint("MissingPermission")
    fun connect(address: String) {
        stopScan()
        disconnect()
        val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
        if (adapter == null || !adapter.isEnabled) {
            listener.onBleStatus(false, "Bluetooth is off")
            return
        }
        val dev = runCatching { adapter.getRemoteDevice(address.trim().uppercase()) }.getOrNull()
        if (dev == null) {
            listener.onBleStatus(false, "Invalid BLE address")
            return
        }
        activeAddress = dev.address
        activeName = dev.name ?: dev.address
        listener.onBleStatus(false, "Connecting BLE $activeName…", activeName)

        gatt = dev.connectGatt(context, false, object : BluetoothGattCallback() {
            override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
                if (newState == BluetoothProfile.STATE_CONNECTED) {
                    connected = true
                    listener.onBleStatus(true, "BLE connected · Discovering GATT…", activeName)
                    g.discoverServices()
                } else {
                    connected = false
                    listener.onBleStatus(false, "BLE disconnected", activeName)
                    runCatching { g.close() }
                    if (gatt === g) gatt = null
                }
            }

            override fun onServicesDiscovered(g: BluetoothGatt, status: Int) {
                if (status != BluetoothGatt.GATT_SUCCESS) {
                    listener.onBleStatus(false, "BLE service discovery failed")
                    return
                }
                val hrChar = g.getService(UUID_HR_SERVICE)?.getCharacteristic(UUID_HR_MEASUREMENT)
                if (hrChar != null) {
                    g.setCharacteristicNotification(hrChar, true)
                    val cccd = hrChar.getDescriptor(UUID_CCCD)
                    if (cccd != null) {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            g.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
                        } else {
                            @Suppress("DEPRECATION")
                            cccd.value = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
                            @Suppress("DEPRECATION")
                            g.writeDescriptor(cccd)
                        }
                    }
                    listener.onBleStatus(true, "BLE Live HR active · $activeName", activeName)
                } else {
                    listener.onBleStatus(false, "Device has no 0x180D HR service")
                }
            }

            override fun onDescriptorWrite(g: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) {
                val batChar = g.getService(UUID_BATTERY_SERVICE)?.getCharacteristic(UUID_BATTERY_LEVEL)
                if (batChar != null) {
                    runCatching { g.readCharacteristic(batChar) }
                }
            }

            @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
            override fun onCharacteristicRead(g: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
                if (characteristic.uuid == UUID_BATTERY_LEVEL) {
                    @Suppress("DEPRECATION")
                    val bytes = characteristic.value ?: return
                    handleBattery(bytes)
                }
            }

            override fun onCharacteristicRead(
                g: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
                status: Int,
            ) {
                if (characteristic.uuid == UUID_BATTERY_LEVEL) {
                    handleBattery(value)
                }
            }

            @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
            override fun onCharacteristicChanged(g: BluetoothGatt, characteristic: BluetoothGattCharacteristic) {
                if (characteristic.uuid == UUID_HR_MEASUREMENT) {
                    @Suppress("DEPRECATION")
                    val bytes = characteristic.value ?: return
                    handleHr(bytes)
                }
            }

            override fun onCharacteristicChanged(
                g: BluetoothGatt,
                characteristic: BluetoothGattCharacteristic,
                value: ByteArray,
            ) {
                if (characteristic.uuid == UUID_HR_MEASUREMENT) {
                    handleHr(value)
                }
            }
        })
    }

    private fun handleBattery(bytes: ByteArray) {
        if (bytes.isNotEmpty()) {
            lastBattery = (bytes[0].toInt() and 0xFF).coerceIn(0, 100)
        }
    }

    private fun handleHr(bytes: ByteArray) {
        val jsonStr = NativeCore.nativeParseBleHr(bytes)
        if (jsonStr.isEmpty()) return
        val j = JSONObject(jsonStr)
        val bpm = j.optInt("bpm", 0)
        val contactSupported = j.optBoolean("contact_supported", false)
        val contactDetected = j.optBoolean("contact_detected", true)
        val rrArr = j.optJSONArray("rr_ms")
        val rr = if (rrArr != null) List(rrArr.length()) { rrArr.getInt(it) } else emptyList()
        listener.onBleSample(
            bpm = bpm,
            rrMs = rr,
            contactLost = contactSupported && !contactDetected,
            battery = lastBattery,
        )
    }

    @SuppressLint("MissingPermission")
    fun disconnect() {
        stopScan()
        connected = false
        runCatching {
            gatt?.disconnect()
            gatt?.close()
        }
        gatt = null
    }
}
