# What an app shrinking its code must keep of the core: JNA, the UniFFI bindings (called by name
# from native code) and the class the core's JNI functions belong to.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class io.github.artcraftandroid.procraft.core.** { *; }
-keep class io.github.artcraftandroid.procraft.canvas.NativeWindows { *; }
-dontwarn java.awt.**
