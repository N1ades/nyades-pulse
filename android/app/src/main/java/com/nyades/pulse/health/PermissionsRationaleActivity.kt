package com.nyades.pulse.health

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.nyades.pulse.ui.GlassCard
import com.nyades.pulse.ui.LiquidBackdrop
import com.nyades.pulse.ui.NyadesPulseTheme
import com.nyades.pulse.ui.PulseColors

class PermissionsRationaleActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            NyadesPulseTheme {
                LiquidBackdrop {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .statusBarsPadding()
                            .padding(20.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Text(
                            "Nyades Pulse · Health Connect Privacy",
                            color = PulseColors.TextPrimary,
                            fontSize = 20.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        GlassCard(accentBorder = true) {
                            Text(
                                "Why Nyades Pulse uses Health Connect",
                                color = PulseColors.Cyan,
                                fontWeight = FontWeight.SemiBold,
                                fontSize = 15.sp,
                            )
                            Spacer(Modifier.height(8.dp))
                            Text(
                                "Nyades Pulse reads health data from your Huawei Watch D3 over local Bluetooth " +
                                    "(Sleep stages, Heart Rate, Resting HR, HRV, Blood Pressure, SpO2, Respiratory Rate, " +
                                    "Steps, Calories, Distance, and Workouts) and writes it directly into Android Health Connect " +
                                    "so Google Fit stays up to date automatically.",
                                color = PulseColors.TextSecondary,
                                fontSize = 13.sp,
                                lineHeight = 19.sp,
                            )
                            Spacer(Modifier.height(10.dp))
                            Text(
                                "• 100% local on-device storage — Nyades Pulse has zero cloud servers, zero analytics, and zero third-party data sharing.\n" +
                                    "• Deterministic record IDs prevent duplicate entries in Google Fit.\n" +
                                    "• You can revoke any category at any time in Android Health Connect settings.",
                                color = PulseColors.TextPrimary,
                                fontSize = 12.sp,
                                lineHeight = 18.sp,
                            )
                        }
                        Button(
                            onClick = { finish() },
                            modifier = Modifier.fillMaxWidth(),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = PulseColors.Cyan,
                                contentColor = Color(0xFF04131E),
                            ),
                            shape = RoundedCornerShape(14.dp),
                        ) {
                            Text("Got it", fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }
        }
    }
}
