# R8 rules for the minified build types (staging, and the benchmarkStaging variant the
# macrobenchmarks run). Each library below also ships consumer rules; these are the ones this
# app depends on staying true, written out so a library change cannot silently drop them.

# Readable stack traces from a staging build.
-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile

# ---- kotlinx.serialization ---------------------------------------------------------------
# Every wire type is @Serializable; the generated serializers are looked up through the
# companion (or the object INSTANCE) and must keep their names and the `serializer()` methods.
-keepattributes RuntimeVisibleAnnotations,AnnotationDefault,InnerClasses,Signature
-if @kotlinx.serialization.Serializable class **
-keepclassmembers class <1> {
    static <1>$Companion Companion;
}
-if @kotlinx.serialization.Serializable class ** {
    static **$* *;
}
-keepclassmembers class <2>$<3> {
    kotlinx.serialization.KSerializer serializer(...);
}
-if @kotlinx.serialization.Serializable class ** {
    public static ** INSTANCE;
}
-keepclassmembers class <1> {
    public static <1> INSTANCE;
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class dev.usetroupe.android.**$$serializer { *; }
-keepclassmembers @kotlinx.serialization.Serializable class dev.usetroupe.android.** {
    *** Companion;
    *** INSTANCE;
    kotlinx.serialization.KSerializer serializer(...);
}
-dontnote kotlinx.serialization.**
-dontwarn kotlinx.serialization.internal.ClassValueReferences

# ---- OkHttp --------------------------------------------------------------------------------
# Optional TLS providers OkHttp probes for at runtime; absent on Android.
-dontwarn okhttp3.internal.platform.**
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
-keepnames class okhttp3.internal.publicsuffix.PublicSuffixDatabase

# ---- Room ----------------------------------------------------------------------------------
# Room instantiates the generated `TroupeDb_Impl` by name.
-keep class * extends androidx.room.RoomDatabase { <init>(); }
-keep @androidx.room.Entity class * { *; }
-keep @androidx.room.Dao interface * { *; }
-dontwarn androidx.room.paging.**

# ---- Compile-time-only annotations referenced from library bytecode ---------------------------
-dontwarn com.google.errorprone.annotations.**
-dontwarn javax.annotation.**
-dontwarn org.jetbrains.annotations.**
-dontwarn java.lang.invoke.StringConcatFactory

# ---- ML Kit (QR scan) ------------------------------------------------------------------------
# ML Kit discovers its component registrars by name from the manifest and calls their no-arg
# constructors; without these R8 strips the constructors and scanning never initialises.
-keep class * implements com.google.firebase.components.ComponentRegistrar { <init>(); }
-keep class com.google.mlkit.**.*Registrar { <init>(); }
