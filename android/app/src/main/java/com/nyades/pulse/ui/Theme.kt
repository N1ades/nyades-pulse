package com.nyades.pulse.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

object PulseColors {
    val Obsidian = Color(0xFF070A12)
    val DeepSlate = Color(0xFF0D1322)
    val GlassSurface = Color(0xCC11192B)
    val GlassElevated = Color(0xE6172238)
    val GlassRim = Color(0x38FFFFFF)
    val GlassRimAccent = Color(0x6638BDF8)
    val Cyan = Color(0xFF38BDF8)
    val CyanSoft = Color(0x2838BDF8)
    val Emerald = Color(0xFF34D399)
    val EmeraldSoft = Color(0x2834D399)
    val Rose = Color(0xFFFB7185)
    val RoseSoft = Color(0x28FB7185)
    val Amber = Color(0xFFFBBF24)
    val Violet = Color(0xFFA78BFA)
    val TextPrimary = Color(0xFFF1F5F9)
    val TextSecondary = Color(0xFF94A3B8)
    val TextMuted = Color(0xFF64748B)
}

private val NyadesDarkScheme = darkColorScheme(
    primary = PulseColors.Cyan,
    onPrimary = Color(0xFF04131E),
    secondary = PulseColors.Emerald,
    tertiary = PulseColors.Rose,
    background = PulseColors.Obsidian,
    surface = PulseColors.DeepSlate,
    surfaceVariant = PulseColors.GlassElevated,
    onBackground = PulseColors.TextPrimary,
    onSurface = PulseColors.TextPrimary,
    onSurfaceVariant = PulseColors.TextSecondary,
    outline = PulseColors.GlassRim,
)

@Composable
fun NyadesPulseTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = NyadesDarkScheme,
        content = content,
    )
}

@Composable
fun GlassCard(
    modifier: Modifier = Modifier,
    accentBorder: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(22.dp),
        color = PulseColors.GlassSurface,
        border = BorderStroke(
            width = 1.dp,
            brush = Brush.linearGradient(
                colors = if (accentBorder) {
                    listOf(PulseColors.GlassRimAccent, PulseColors.GlassRim)
                } else {
                    listOf(PulseColors.GlassRim, Color(0x14FFFFFF))
                },
            ),
        ),
    ) {
        Column(
            modifier = Modifier
                .background(
                    Brush.verticalGradient(
                        colors = listOf(Color(0x14FFFFFF), Color.Transparent),
                    ),
                )
                .padding(16.dp),
            content = content,
        )
    }
}

@Composable
fun LiquidBackdrop(content: @Composable () -> Unit) {
    Box(
        modifier = Modifier.background(
            Brush.verticalGradient(
                colors = listOf(
                    Color(0xFF0A1224),
                    PulseColors.Obsidian,
                    Color(0xFF070910),
                ),
            ),
        ),
    ) {
        content()
    }
}
