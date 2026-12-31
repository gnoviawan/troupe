package dev.usetroupe.android.feature.hosts

import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.google.zxing.qrcode.encoder.Encoder

internal actual fun qrCode(text: String): QrCode {
    val matrix = Encoder.encode(text, ErrorCorrectionLevel.L).matrix
    return QrCode(matrix.width) { x, y -> matrix.get(x, y) == 1.toByte() }
}
