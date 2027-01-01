-keep class com.doraemon.windsend.runtime.RustRuntime { *; }
-keep class com.doraemon.windsend.protocol.RustProtocol { *; }
-keep class com.doraemon.windsend.sync.DropProtocol { *; }
-keep class com.doraemon.windsend.ui.rust.RustUi { *; }
-keep class com.doraemon.windsend.ui.rust.CanvasPort { *; }
-keep interface com.doraemon.windsend.protocol.RangePort { *; }
-keepclassmembers class * implements com.doraemon.windsend.protocol.RangePort { public *; }
-keep interface com.doraemon.windsend.sync.DropIo { *; }
-keepclassmembers class * implements com.doraemon.windsend.sync.DropIo { public *; }

# Keep kotlinx.serialization generated serializers and custom KSerializer objects under R8 full mode.
-keepattributes *Annotation*, Signature, InnerClasses, EnclosingMethod
-dontnote kotlinx.serialization.AnnotationsKt

-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.doraemon.windsend.**$$serializer { *; }
-keepclassmembers class com.doraemon.windsend.** {
    *** Companion;
}
-keepclasseswithmembers class com.doraemon.windsend.** {
    kotlinx.serialization.KSerializer serializer(...);
}
# Custom wire enum serializers referenced via @Serializable(with = ...Serializer::class)
-keep class com.doraemon.windsend.protocol.WireEnumSerializer { *; }
-keep class * extends com.doraemon.windsend.protocol.WireEnumSerializer { *; }
-keepclassmembers enum com.doraemon.windsend.** {
    public static **[] values();
    public static ** valueOf(java.lang.String);
}
# Preserve typed exception class names in Release diagnostic logs and exported bundles.
-keepnames class com.doraemon.windsend.protocol.ProtocolException
-keepnames class com.doraemon.windsend.protocol.ProtocolException$*
-keepnames class com.doraemon.windsend.protocol.discovery.DiscoveryException
-keepnames class com.doraemon.windsend.protocol.discovery.DiscoveryException$*
-keepnames class com.doraemon.windsend.platform.ClipboardImageTooLargeException
-keepnames class com.doraemon.windsend.backup.InvalidBackup
-keepnames class com.doraemon.windsend.backup.UnsupportedBackup
-keepnames class com.doraemon.windsend.backup.BackupTooLarge
-keepnames class com.doraemon.windsend.backup.UnlockFailed
-keepnames class com.doraemon.windsend.data.DevicesChanged
