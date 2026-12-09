# Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
# Injector runs by class name through app_process, TenkaiPlugin and the receiver are found by name; libadb and
# conscrypt reach their own classes reflectively
-keep class id.haonlabs.tenkai.** { *; }
-keep class io.github.muntashirakon.** { *; }
-keep class org.conscrypt.** { *; }
-keep class sun.security.** { *; }
-dontwarn **
