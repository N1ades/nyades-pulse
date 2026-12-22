package com.nyades.pulse.weather

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import kotlin.math.roundToInt

data class WeatherData(
    val city: String,
    val tempC: Int,
    val lowC: Int,
    val highC: Int,
    val humidity: Int,
    val windKmh: Int,
    val wmoCode: Int,
)

object WeatherFetcher {
    fun fetchOpenMeteo(cityQuery: String): WeatherData {
        val q = URLEncoder.encode(cityQuery.trim().ifBlank { "Tokyo" }, "UTF-8")
        val geoJson = httpGet("https://geocoding-api.open-meteo.com/v1/search?name=$q&count=1&language=en&format=json")
        val results = JSONObject(geoJson).optJSONArray("results")
            ?: throw IllegalStateException("City '$cityQuery' not found")
        if (results.length() == 0) throw IllegalStateException("City '$cityQuery' not found")
        val loc = results.getJSONObject(0)
        val name = loc.optString("name", cityQuery)
        val lat = loc.getDouble("latitude")
        val lon = loc.getDouble("longitude")

        val wxJson = httpGet(
            "https://api.open-meteo.com/v1/forecast?latitude=$lat&longitude=$lon" +
                "&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m" +
                "&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto",
        )
        val root = JSONObject(wxJson)
        val cur = root.getJSONObject("current")
        val daily = root.optJSONObject("daily")
        val tempC = cur.optDouble("temperature_2m", 20.0).roundToInt()
        val lowC = daily?.optJSONArray("temperature_2m_min")?.optDouble(0, tempC - 3.0)?.roundToInt() ?: (tempC - 3)
        val highC = daily?.optJSONArray("temperature_2m_max")?.optDouble(0, tempC + 3.0)?.roundToInt() ?: (tempC + 3)
        val hum = cur.optInt("relative_humidity_2m", 55).coerceIn(0, 100)
        val wind = cur.optDouble("wind_speed_10m", 10.0).roundToInt().coerceIn(1, 200)
        val wmo = cur.optInt("weather_code", 1)

        return WeatherData(
            city = name,
            tempC = tempC,
            lowC = lowC,
            highC = highC,
            humidity = hum,
            windKmh = wind,
            wmoCode = wmo,
        )
    }

    private fun httpGet(url: String): String {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = 8000
            readTimeout = 8000
            setRequestProperty("User-Agent", "NyadesPulseAndroid/0.6")
        }
        try {
            if (conn.responseCode !in 200..299) {
                throw IllegalStateException("HTTP ${conn.responseCode}")
            }
            return conn.inputStream.bufferedReader().use { it.readText() }
        } finally {
            conn.disconnect()
        }
    }
}
