package de.sona.ime

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.text.InputFilter
import android.text.InputType
import android.view.View
import android.widget.*

internal enum class EditMode(val title:String){
    OFF("Aus"), LOCAL("Lokal"), CLAUDE("Claude")
}

internal const val defaultModel="claude-haiku-4-5"
internal val Context.editMode:EditMode get() =
    EditMode.entries.find{it.name==prefs.getString("correction","OFF")} ?: EditMode.OFF

internal class Correction(private val host:Activity,private val changed:()->Unit):LinearLayout(host){
    private val choices=LinearLayout(host)
    private val summary=host.label("",15,slate)
    private val model=host.action("",slate,Color.WHITE){edit(true)}
    private val dictionary=host.action("Persönliches Wörterbuch",slate,Color.WHITE){edit(false)}

    init {
        orientation=VERTICAL
        addView(host.label("Diktatkorrektur",19).apply{typeface=Typeface.DEFAULT_BOLD})
        fun row(view:View,height:Int){
            addView(view,LayoutParams(-1,if(height>0)host.dp(height) else -2).apply{topMargin=host.dp(8)})
        }
        row(choices,50)
        EditMode.entries.forEach { option ->
            val button=host.action(option.title,ink,Color.WHITE){
                if(option==EditMode.CLAUDE && host.editMode!=option){
                    AlertDialog.Builder(host).setTitle("Mit Claude korrigieren?")
                        .setMessage("Nach Stopp geht der fertige Diktattext an Anthropic, auch bei Vosk und Mock. Sona nutzt deine bestehende Claude-Anmeldung. Nur bei ausdrücklicher Freigabe durch Anthropic verwenden. Es gelten die Nutzungslimits deines Kontos. Du kannst die Korrektur vor jeder Aufnahme ausschalten.")
                        .setNegativeButton("Zurück",null)
                        .setPositiveButton("Claude aktivieren"){_,_->select(option)}.show()
                }else select(option)
            }
            choices.addView(button,LayoutParams(0,-1,1f).apply{
                if(option==EditMode.LOCAL)setMargins(host.dp(5),0,host.dp(5),0)
            })
        }
        row(summary,-2)
        row(model,50)
        row(dictionary,50)
        render()
    }
    private fun select(option:EditMode){
        host.prefs.edit().putString("correction",option.name).apply()
        render()
        changed()
    }
    fun render(){
        val selected=host.editMode
        EditMode.entries.forEachIndexed { index,option ->
            val button=choices.getChildAt(index) as Button
            button.isSelected=selected==option
            button.background=host.box(if(button.isSelected)mint else 0xffdce6e2.toInt())
            button.setTextColor(ink)
        }
        summary.text=when(selected){
            EditMode.OFF -> "Nach Stopp wird direkt der Originaltext eingefügt."
            EditMode.LOCAL -> "Ohne KI · Wörterbuch, Fülllaute, Satzanfang und Satzende. Die Korrektur bleibt auf dem Gerät."
            EditMode.CLAUDE -> "Sona sendet den Endtext über die Claude-Anmeldung an Anthropic. Die Aufnahme bleibt bei der gewählten Spracherkennung. Vor dem Einfügen kannst du beide Fassungen prüfen."
        }
        model.visibility=if(selected==EditMode.CLAUDE)View.VISIBLE else View.GONE
        model.text="Modell · "+host.prefs.getString("correctionModel",defaultModel)
        dictionary.visibility=if(selected==EditMode.OFF)View.GONE else View.VISIBLE
    }
    private fun edit(isModel:Boolean){
        val key=if(isModel)"correctionModel" else "dictionary"
        val input=EditText(host).apply{
            isSaveEnabled=false
            inputType=InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            if(isModel)setSingleLine() else {
                inputType=inputType or InputType.TYPE_TEXT_FLAG_MULTI_LINE
                minLines=3
                maxLines=6
            }
            filters=arrayOf(InputFilter.LengthFilter(if(isModel)96 else 4096))
            setText(host.prefs.getString(key,if(isModel)defaultModel else ""))
        }
        val dialog=AlertDialog.Builder(host)
            .setTitle(if(isModel)"Claude-Modell" else "Persönliches Wörterbuch")
            .setMessage(if(isModel)"Modell-ID eingeben. Leer lassen für $defaultModel."
                else "Ein Wort pro Zeile, z. B. Sona oder GitHub. Sona passt die Schreibweise lokal an. Nur im Diktat verwendete Begriffe erscheinen im Text für Claude.")
            .setView(input).setNegativeButton("Abbrechen",null).setPositiveButton("Speichern",null).show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val value=input.text.toString().trim().ifEmpty{if(isModel)defaultModel else ""}
            if(isModel && !value.matches(Regex("claude-[a-zA-Z0-9._-]{1,89}"))){
                input.error="Gültige Claude-Modell-ID eingeben"
            }else if(!isModel && (value.toByteArray().size>8192 || value.lines().any{line->
                    line.trim().any{it.isWhitespace()} || line.trim().length>96
                })){
                input.error="Pro Zeile ein Wort bis 96 Zeichen, insgesamt bis 8 KB"
            }else{
                host.prefs.edit().putString(key,value).apply()
                render()
                dialog.dismiss()
            }
        }
    }
}
