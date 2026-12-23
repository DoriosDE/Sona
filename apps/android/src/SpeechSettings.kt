package de.sona.ime

import android.content.Context

internal val Context.mode: SpeechMode get()=SpeechMode.stored(prefs.getString("provider",null)) ?: SpeechMode.VOSK
/** Provider and where it runs. */
internal val SpeechMode.badge get()=t("speech."+name.lowercase())
internal fun Context.useMode(mode:SpeechMode)=prefs.edit().putString("provider",mode.name).apply()

/** The mock replaces the provider for tests and gives it back afterwards. */
internal fun Context.useMock(on:Boolean){
    if(on==(mode==SpeechMode.MOCK))return
    if(on)prefs.edit().putString("providerBeforeMock",mode.name).putString("provider",SpeechMode.MOCK.name).apply()
    else useMode(SpeechMode.stored(prefs.getString("providerBeforeMock",null))?.takeIf{it!=SpeechMode.MOCK} ?: SpeechMode.VOSK)
}
/** After signing out. Also applies to the provider that waits behind the mock. */
internal fun Context.leaveMode(gone:SpeechMode){
    if(mode==gone)useMode(SpeechMode.VOSK)
    if(SpeechMode.stored(prefs.getString("providerBeforeMock",null))==gone)prefs.edit().remove("providerBeforeMock").apply()
}
