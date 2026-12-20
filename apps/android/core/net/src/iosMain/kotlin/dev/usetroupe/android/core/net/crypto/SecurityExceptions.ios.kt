package dev.usetroupe.android.core.net.crypto

actual open class GeneralSecurityException actual constructor(message: String?) : Exception(message)

actual open class InvalidKeyException actual constructor(message: String?) : GeneralSecurityException(message)

actual open class SignatureException actual constructor(message: String?) : GeneralSecurityException(message)
