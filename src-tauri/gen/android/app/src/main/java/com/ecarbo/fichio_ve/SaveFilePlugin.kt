package com.ecarbo.fichio_ve

import android.app.Activity
import android.content.Intent
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class SaveFileOptions {
  lateinit var sourcePath: String
  var fileName: String = "fichio-ve.zip"
}

@TauriPlugin
class SaveFilePlugin(private val activity: Activity) : Plugin(activity) {
  private var pending: SaveFileOptions? = null

  @Command
  fun saveFile(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(SaveFileOptions::class.java)
      pending = args

      val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
      intent.addCategory(Intent.CATEGORY_OPENABLE)
      intent.type = "application/zip"
      intent.putExtra(Intent.EXTRA_TITLE, args.fileName)
      intent.addFlags(
        Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
          Intent.FLAG_GRANT_READ_URI_PERMISSION
      )

      startActivityForResult(invoke, intent, "saveFileResult")
    } catch (ex: Exception) {
      pending = null
      invoke.reject(ex.message ?: "No se pudo abrir el selector de guardado")
    }
  }

  @ActivityCallback
  fun saveFileResult(invoke: Invoke, result: ActivityResult) {
    val args = pending
    pending = null

    if (result.resultCode != Activity.RESULT_OK || args == null) {
      invoke.reject("Guardado cancelado")
      return
    }

    val uri = result.data?.data
    if (uri == null) {
      invoke.reject("El destino elegido no es válido")
      return
    }

    try {
      val source = File(args.sourcePath)
      if (!source.isFile) {
        invoke.reject("El archivo temporal de exportación no existe")
        return
      }

      activity.contentResolver.openOutputStream(uri, "wt")?.use { output ->
        source.inputStream().use { input ->
          input.copyTo(output)
        }
      } ?: run {
        invoke.reject("No se pudo abrir el destino elegido")
        return
      }

      invoke.resolve()
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "No se pudo escribir el archivo en el destino")
    }
  }
}
