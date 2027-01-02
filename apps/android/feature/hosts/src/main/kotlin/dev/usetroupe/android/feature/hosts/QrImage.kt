package dev.usetroupe.android.feature.hosts

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.google.zxing.qrcode.encoder.ByteMatrix
import com.google.zxing.qrcode.encoder.Encoder
import dev.usetroupe.android.core.design.TroupeRadii

/** [text] as a QR code, black on white in both themes: a camera needs that contrast. */
@Composable
internal fun QrImage(text: String, label: String, modifier: Modifier = Modifier) {
    val code = remember(text) { qrMatrix(text) }
    Canvas(
        modifier
            .aspectRatio(1f)
            .background(Color.White, TroupeRadii.XlShape)
            .padding(16.dp)
            .semantics {
                contentDescription = label
                role = Role.Image
            },
    ) {
        // Whole pixels, so no hairline shows between two dark modules.
        val module = (size.minDimension / code.width).toInt().coerceAtLeast(1).toFloat()
        val start = (size.minDimension - module * code.width) / 2f
        for (y in 0 until code.height) {
            for (x in 0 until code.width) {
                if (code.get(x, y) == 1.toByte()) drawRect(Color.Black, Offset(start + x * module, start + y * module), Size(module, module))
            }
        }
    }
}

internal fun qrMatrix(text: String): ByteMatrix = Encoder.encode(text, ErrorCorrectionLevel.L).matrix
