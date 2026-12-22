package de.sona.ime

import android.Manifest.permission.RECORD_AUDIO
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.widget.*

internal fun Context.systemLanguageTag():String {
    val system=if(android.os.Build.VERSION.SDK_INT>=33)
        getSystemService(android.app.LocaleManager::class.java)?.systemLocales
    else null
    val locales=system ?: android.content.res.Resources.getSystem().configuration.locales
    return if(locales.isEmpty) "" else locales[0].toLanguageTag()
}

internal const val ink = 0xff172d32.toInt()
internal const val mint = 0xffa6f3c7.toInt()
internal const val slate = 0xff30494d.toInt()
internal fun Context.dp(n: Int) = (resources.displayMetrics.density*n).toInt()
internal fun Context.box(color: Int, radius: Int = 16) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = dp(radius).toFloat()
}
internal fun Context.label(value: String, size: Int, color: Int = ink) = TextView(this).apply {
    text = value
    textSize = size.toFloat()
    setTextColor(color)
    gravity = Gravity.CENTER_VERTICAL
}
internal fun Context.action(value: String, bg: Int, fg: Int, click: () -> Unit) = Button(this).apply {
    isAllCaps = false
    text = value
    textSize = 15f
    typeface = Typeface.DEFAULT_BOLD
    background = box(bg)
    setTextColor(fg)
    setPadding(dp(6),0,dp(6),0)
    setOnClickListener { click() }
}
internal val Context.prefs get() = getSharedPreferences("sona", Context.MODE_PRIVATE)
internal val Context.allowed get() = checkSelfPermission(RECORD_AUDIO) == PERMISSION_GRANTED
internal val Context.imm get() = getSystemService(InputMethodManager::class.java)

class Setup : Activity() {
    private lateinit var mic: Button
    private lateinit var enable: Button
    private lateinit var select: Button
    private val test by lazy { EditText(this) }
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val root = ScrollView(this).apply {
            isFillViewport = true
        }
        val stack = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(22),dp(26),dp(22),dp(30))
            isFocusableInTouchMode = true
        }
        fun row(view: View, top: Int, height: Int = -2) {
            stack.addView(view,LinearLayout.LayoutParams(-1,if(height>0) dp(height) else height).apply {topMargin=dp(top)})
        }
        row(label("SONA    /    "+packageManager.getPackageInfo(packageName,0).versionName,13).apply { letterSpacing=.14f; typeface=Typeface.DEFAULT_BOLD },0)
        row(label("Diktieren mit Sona",29).apply { typeface=Typeface.DEFAULT_BOLD },12)
        row(label("Diktiertastatur für Android",16,slate),8)
        mic=action("",ink,Color.WHITE) {
            if (allowed || (prefs.getBoolean("asked",false) && !shouldShowRequestPermissionRationale(RECORD_AUDIO))) {
                startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,Uri.parse("package:$packageName")))
            } else {
                prefs.edit().putBoolean("asked",true).apply()
                requestPermissions(arrayOf(RECORD_AUDIO),1)
            }
        }
        enable=action("",ink,Color.WHITE) { startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)) }
        select=action("",ink,Color.WHITE) { imm.showInputMethodPicker() }
        row(mic,24,54)
        row(enable,10,54)
        row(select,10,54)
        row(Providers(this),24)
        row(label("Diktat ausprobieren",19).apply { typeface=Typeface.DEFAULT_BOLD },24)
        row(label("Tippe ins Feld und starte die Aufnahme. Mit Stopp übernimmst du den Text.",15,slate),6)
        row(test.apply {
            hint="Hier tippen …"
            setTextColor(ink)
            setHintTextColor(slate)
            setPadding(dp(15),dp(12),dp(15),dp(12))
            background=box(Color.WHITE)
            minLines=2
            isSaveEnabled=false
            gravity=Gravity.TOP
        },12)
        root.addView(stack)
        // Shrinks the scroll view above the keyboard, which then scrolls to the focused field.
        setContentView(FrameLayout(this).apply {
            setBackgroundColor(0xfff3f6f2.toInt())
            fitsSystemWindows = true
            addView(root,-1,-1)
        })
        stack.requestFocus()
    }
    private fun refresh() {
        val active=imm.enabledInputMethodList.any { it.packageName==packageName }
        val selected=Settings.Secure.getString(contentResolver,Settings.Secure.DEFAULT_INPUT_METHOD)?.startsWith("$packageName/")==true
        fun step(button:Button,ok:Boolean,number:Int,title:String) {
            button.text=if(ok)"✓   $title" else "$number    $title"
            button.background=box(if(ok)mint else ink)
            button.setTextColor(if(ok)ink else Color.WHITE)
        }
        step(mic,allowed,1,if(allowed)"Mikrofon freigegeben" else "Mikrofon freigeben")
        step(enable,active,2,if(active)"Sona aktiviert" else "Tastatur aktivieren")
        step(select,selected,3,if(selected)"Sona ausgewählt" else "Sona auswählen")
    }
    override fun onResume() {super.onResume();refresh()}
    override fun onWindowFocusChanged(hasFocus:Boolean) {super.onWindowFocusChanged(hasFocus);if(hasFocus)refresh()}
}
