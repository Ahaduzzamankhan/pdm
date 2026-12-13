# PDM Android — keep the UniFFI-generated JNA/JNI glue in release builds.
-keep class uniffi.** { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
