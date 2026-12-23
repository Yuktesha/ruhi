-keep class org.ruhos.ruhi.ime.nativebridge.RuhiNativeBridge {
    *;
}
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
-keep class org.ruhos.ruhi.ime.nativebridge.EngineSnapshot { *; }
-keep class org.ruhos.ruhi.ime.config.RuhiImeSettings { *; }
-dontwarn org.json.**
