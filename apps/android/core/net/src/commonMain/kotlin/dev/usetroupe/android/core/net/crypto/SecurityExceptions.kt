package dev.usetroupe.android.core.net.crypto

// The JVM actuals are the `java.security` classes themselves, so Android code that catches
// them keeps catching every exception this module throws.

expect open class GeneralSecurityException(message: String?) : Exception

expect open class InvalidKeyException(message: String?) : GeneralSecurityException

expect open class SignatureException(message: String?) : GeneralSecurityException
