package de.sona.ime

/** A review belongs to one editor and can produce at most one insertion. */
internal class Output(val original:String,val suggestion:String?) {
    private var closed=false
    fun take(corrected:Boolean):String? {
        if(closed)return null
        val choice=if(corrected)suggestion else original
        if(choice!=null)closed=true
        return choice
    }
    fun discard(){closed=true}
}
