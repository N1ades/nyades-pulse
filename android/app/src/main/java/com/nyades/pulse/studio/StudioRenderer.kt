package com.nyades.pulse.studio

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.net.Uri
import java.nio.ByteBuffer
import kotlin.math.max

enum class StudioStylePreset(val id: String, val label: String) {
    LIQUID_GLASS("liquid_glass", "Liquid Glass"),
    NEON_HUD("neon_hud", "Neon HUD"),
    MINIMAL("minimal", "Minimal"),
    PHOTO_CARD("photo_card", "Photo Card"),
}

data class StudioDesign(
    val name: String = "Nyades Glass",
    val preset: StudioStylePreset = StudioStylePreset.LIQUID_GLASS,
    val photoUri: String? = null,
    val dimPct: Int = 25,
    val accentHex: String = "#38BDF8",
    val caption: String = "",
    val clockStyle: Int = 2,
    val clockColor: String = "#FFFFFFFF",
    val widgetTL: Int = 6,  // HeartRate
    val widgetTR: Int = 15, // Battery
    val widgetBL: Int = 5,  // Steps
    val widgetBR: Int = 2,  // Weather
)

object StudioRenderer {
    fun renderWatchBitmap(
        context: Context,
        design: StudioDesign,
        width: Int = 408,
        height: Int = 480,
    ): Bitmap {
        val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val c = Canvas(bmp)
        val accent = runCatching { Color.parseColor(design.accentHex) }.getOrDefault(0xFF38BDF8.toInt())

        // 1. Background: user photo or procedural Liquid Glass / Neon / Minimal backdrop
        val sourceBmp = design.photoUri?.let { loadScaledPhoto(context, Uri.parse(it), width, height) }
        if (sourceBmp != null) {
            val scale = max(width.toFloat() / sourceBmp.width, height.toFloat() / sourceBmp.height)
            val dw = sourceBmp.width * scale
            val dh = sourceBmp.height * scale
            val dx = (width - dw) * 0.5f
            val dy = (height - dh) * 0.5f
            c.drawBitmap(sourceBmp, null, RectF(dx, dy, dx + dw, dy + dh), Paint(Paint.FILTER_BITMAP_FLAG))
            sourceBmp.recycle()
        } else {
            drawProceduralBackdrop(c, width.toFloat(), height.toFloat(), design.preset, accent)
        }

        // 2. Dim veil for crisp watch clock legibility
        val dimAlpha = ((design.dimPct.coerceIn(0, 80) * 255) / 100)
        if (dimAlpha > 0) {
            c.drawColor(Color.argb(dimAlpha, 5, 8, 16))
        }

        // 3. Preset frame & decorative Liquid Glass rim
        when (design.preset) {
            StudioStylePreset.LIQUID_GLASS -> {
                val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    strokeWidth = 4f
                    shader = LinearGradient(
                        0f, 0f, width.toFloat(), height.toFloat(),
                        Color.argb(170, 255, 255, 255),
                        Color.argb(130, Color.red(accent), Color.green(accent), Color.blue(accent)),
                        Shader.TileMode.CLAMP,
                    )
                }
                c.drawRoundRect(RectF(14f, 14f, width - 14f, height - 14f), 64f, 64f, rim)
                val topGlow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    shader = RadialGradient(
                        width * 0.5f, 40f, width * 0.6f,
                        Color.argb(72, Color.red(accent), Color.green(accent), Color.blue(accent)),
                        Color.TRANSPARENT,
                        Shader.TileMode.CLAMP,
                    )
                }
                c.drawRect(0f, 0f, width.toFloat(), height * 0.5f, topGlow)
            }
            StudioStylePreset.NEON_HUD -> {
                val grid = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    color = Color.argb(36, Color.red(accent), Color.green(accent), Color.blue(accent))
                    strokeWidth = 1.5f
                }
                var y = 60f
                while (y < height) {
                    c.drawLine(24f, y, width - 24f, y, grid)
                    y += 48f
                }
                val corner = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    strokeWidth = 5f
                    color = accent
                }
                c.drawRoundRect(RectF(18f, 18f, width - 18f, height - 18f), 54f, 54f, corner)
            }
            StudioStylePreset.PHOTO_CARD -> {
                val card = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    shader = LinearGradient(
                        0f, height * 0.55f, 0f, height.toFloat(),
                        Color.TRANSPARENT,
                        Color.argb(195, 6, 9, 18),
                        Shader.TileMode.CLAMP,
                    )
                }
                c.drawRect(0f, height * 0.55f, width.toFloat(), height.toFloat(), card)
            }
            StudioStylePreset.MINIMAL -> Unit
        }

        // 4. Optional user caption at bottom center
        if (design.caption.isNotBlank()) {
            val txtPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                color = Color.argb(225, 244, 248, 255)
                textSize = 26f
                textAlign = Paint.Align.CENTER
                setShadowLayer(8f, 0f, 2f, Color.argb(180, 0, 0, 0))
            }
            c.drawText(design.caption.trim().take(24), width * 0.5f, height - 42f, txtPaint)
        }
        return bmp
    }

    private fun drawProceduralBackdrop(
        c: Canvas,
        w: Float,
        h: Float,
        preset: StudioStylePreset,
        accent: Int,
    ) {
        val bg = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(
                0f, 0f, w, h,
                when (preset) {
                    StudioStylePreset.NEON_HUD -> Color.rgb(9, 7, 26)
                    StudioStylePreset.MINIMAL -> Color.rgb(10, 13, 20)
                    else -> Color.rgb(8, 16, 30)
                },
                Color.rgb(6, 8, 14),
                Shader.TileMode.CLAMP,
            )
        }
        c.drawRect(0f, 0f, w, h, bg)

        val orb1 = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = RadialGradient(
                w * 0.25f, h * 0.28f, w * 0.55f,
                Color.argb(145, Color.red(accent), Color.green(accent), Color.blue(accent)),
                Color.TRANSPARENT,
                Shader.TileMode.CLAMP,
            )
        }
        c.drawCircle(w * 0.25f, h * 0.28f, w * 0.55f, orb1)

        val orb2 = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = RadialGradient(
                w * 0.82f, h * 0.72f, w * 0.5f,
                Color.argb(115, 168, 85, 247),
                Color.TRANSPARENT,
                Shader.TileMode.CLAMP,
            )
        }
        c.drawCircle(w * 0.82f, h * 0.72f, w * 0.5f, orb2)
    }

    private fun loadScaledPhoto(context: Context, uri: Uri, targetW: Int, targetH: Int): Bitmap? {
        return runCatching {
            val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, opts) }
            var sample = 1
            while (opts.outWidth / (sample * 2) >= targetW && opts.outHeight / (sample * 2) >= targetH) {
                sample *= 2
            }
            val dec = BitmapFactory.Options().apply {
                inSampleSize = sample
                inPreferredConfig = Bitmap.Config.ARGB_8888
            }
            context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, dec) }
        }.getOrNull()
    }

    fun bitmapToRgbaBytes(bmp: Bitmap): ByteArray {
        val buf = ByteBuffer.allocate(bmp.width * bmp.height * 4)
        bmp.copyPixelsToBuffer(buf)
        return buf.array()
    }
}
