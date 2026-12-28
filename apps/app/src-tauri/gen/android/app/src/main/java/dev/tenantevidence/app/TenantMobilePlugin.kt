package dev.tenantevidence.app

import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.activity.result.ActivityResult
import androidx.core.content.FileProvider
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

@TauriPlugin
class TenantMobilePlugin(private val activity: Activity) : Plugin(activity) {
  private val pendingPhotos = mutableMapOf<Long, File>()

  private fun createIncomingDir(): File {
    val root = File(activity.cacheDir, "incoming")
    if (root.exists() && !root.isDirectory) {
      throw IOException("App cache incoming path is not a directory")
    }
    if (!root.exists() && !root.mkdirs()) {
      throw IOException("Could not create app cache incoming directory")
    }
    val stamp = System.currentTimeMillis()
    var dir = File(root, stamp.toString())
    var suffix = 1
    while (!dir.mkdirs()) {
      if (!dir.exists()) {
        throw IOException("Could not create app cache directory")
      }
      dir = File(root, "$stamp-$suffix")
      suffix += 1
    }
    return dir
  }

  private fun cleanupDir(dir: File?) {
    if (dir == null) {
      return
    }
    dir.listFiles()?.forEach { file -> file.delete() }
    dir.delete()
  }

  private fun cleanupPendingFile(file: File?) {
    if (file == null) {
      return
    }
    file.delete()
    val parent = file.parentFile
    if (parent != null && parent.list()?.isEmpty() == true) {
      parent.delete()
    }
  }

  private fun clearPendingPhotos() {
    pendingPhotos.values.forEach { cleanupPendingFile(it) }
    pendingPhotos.clear()
  }

  private fun sanitizeName(raw: String?, fallback: String): String {
    val base = (raw ?: "").substringAfterLast('/').substringAfterLast('\\')
    val cleaned = base.replace(Regex("[^A-Za-z0-9._-]"), "_").trim('.').take(120)
    return if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") fallback else cleaned
  }

  private fun uniqueFile(dir: File, name: String): File {
    var candidate = File(dir, name)
    if (!candidate.exists()) {
      return candidate
    }
    val dot = name.lastIndexOf('.')
    val stem = if (dot > 0) name.substring(0, dot) else name
    val suffix = if (dot > 0) name.substring(dot) else ""
    var index = 1
    while (candidate.exists()) {
      candidate = File(dir, "$stem-$index$suffix")
      index += 1
    }
    return candidate
  }

  private fun displayName(uri: Uri): String? {
    var name: String? = null
    try {
      val cursor = activity.contentResolver.query(
        uri,
        arrayOf(OpenableColumns.DISPLAY_NAME),
        null,
        null,
        null
      )
      if (cursor != null) {
        cursor.use {
          if (it.moveToFirst()) {
            val index = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (index >= 0) {
              name = it.getString(index)
            }
          }
        }
      }
    } catch (_: Exception) {
    }
    return name ?: uri.lastPathSegment
  }

  private fun copyUriToFile(uri: Uri, dest: File, maxBytes: Long, label: String) {
    val input = activity.contentResolver.openInputStream(uri)
      ?: throw IOException("Could not open selected file")
    try {
      input.use { stream ->
        FileOutputStream(dest).use { output ->
          val buffer = ByteArray(64 * 1024)
          var total = 0L
          while (true) {
            val read = stream.read(buffer)
            if (read < 0) {
              break
            }
            if (read == 0) {
              continue
            }
            total += read
            if (total > maxBytes) {
              throw IOException("$label exceeds the size limit")
            }
            output.write(buffer, 0, read)
          }
        }
      }
    } catch (ex: Exception) {
      dest.delete()
      throw ex
    }
  }

  @Command
  fun takePhoto(invoke: Invoke) {
    clearPendingPhotos()
    var dir: File? = null
    var file: File? = null
    try {
      dir = createIncomingDir()
      val stamp = System.currentTimeMillis()
      file = File(dir, "camera-$stamp.jpg")
      if (!file.createNewFile()) {
        throw IOException("Could not create camera output file")
      }
      val uri = FileProvider.getUriForFile(
        activity,
        "${activity.packageName}.fileprovider",
        file
      )
      val intent = Intent(MediaStore.ACTION_IMAGE_CAPTURE).apply {
        putExtra(MediaStore.EXTRA_OUTPUT, uri)
        addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        clipData = ClipData.newUri(activity.contentResolver, "photo", uri)
      }
      pendingPhotos[invoke.id] = file
      try {
        startActivityForResult(invoke, intent, "takePhotoResult")
      } catch (ex: Exception) {
        pendingPhotos.remove(invoke.id)
        file.delete()
        dir.delete()
        invoke.reject("No camera app available", ex)
      }
    } catch (ex: Exception) {
      file?.delete()
      cleanupDir(dir)
      invoke.reject(ex.message ?: "Could not start camera")
    }
  }

  @ActivityCallback
  fun takePhotoResult(invoke: Invoke, result: ActivityResult) {
    val file = pendingPhotos.remove(invoke.id)
    try {
      if (result.resultCode != Activity.RESULT_OK) {
        file?.delete()
        file?.parentFile?.let { parent ->
          if (parent.list()?.isEmpty() == true) {
            parent.delete()
          }
        }
        invoke.resolve(JSObject())
        return
      }
      if (file == null || !file.isFile || file.length() <= 0L) {
        file?.delete()
        file?.parentFile?.let { parent ->
          if (parent.list()?.isEmpty() == true) {
            parent.delete()
          }
        }
        invoke.reject("Camera did not return a photo")
        return
      }
      if (file.length() > MAX_PHOTO_BYTES) {
        file.delete()
        file.parentFile?.let { parent ->
          if (parent.list()?.isEmpty() == true) {
            parent.delete()
          }
        }
        invoke.reject("Photo exceeds the 25 MiB limit")
        return
      }
      val response = JSObject()
      response.put("path", file.absolutePath)
      invoke.resolve(response)
    } catch (ex: Exception) {
      cleanupPendingFile(file)
      invoke.reject(ex.message ?: "Could not read camera photo")
    }
  }

  @Command
  fun pickImages(invoke: Invoke) {
    try {
      val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = "image/*"
        putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      startActivityForResult(invoke, intent, "pickImagesResult")
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "Could not open photo picker")
    }
  }

  @ActivityCallback
  fun pickImagesResult(invoke: Invoke, result: ActivityResult) {
    val response = JSObject()
    val paths = JSArray()
    if (result.resultCode != Activity.RESULT_OK) {
      response.put("paths", paths)
      invoke.resolve(response)
      return
    }
    val data = result.data
    val uris = mutableListOf<Uri>()
    val clip = data?.clipData
    if (clip != null) {
      for (index in 0 until clip.itemCount) {
        uris.add(clip.getItemAt(index).uri)
      }
    } else {
      data?.data?.let { uris.add(it) }
    }
    if (uris.isEmpty()) {
      response.put("paths", paths)
      invoke.resolve(response)
      return
    }
    if (uris.size > MAX_PHOTOS) {
      invoke.reject("Too many photos selected (limit 20)")
      return
    }
    var dir: File? = null
    try {
      dir = createIncomingDir()
      for (uri in uris) {
        val name = sanitizeName(displayName(uri), "photo.jpg")
        val dest = uniqueFile(dir, name)
        copyUriToFile(uri, dest, MAX_PHOTO_BYTES, "Photo")
        paths.put(dest.absolutePath)
      }
      response.put("paths", paths)
      invoke.resolve(response)
    } catch (ex: Exception) {
      cleanupDir(dir)
      invoke.reject(ex.message ?: "Could not read selected photos")
    }
  }

  @Command
  fun pickVaultFile(invoke: Invoke) {
    try {
      val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
        addCategory(Intent.CATEGORY_OPENABLE)
        type = "*/*"
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      startActivityForResult(invoke, intent, "pickVaultFileResult")
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "Could not open vault file picker")
    }
  }

  @ActivityCallback
  fun pickVaultFileResult(invoke: Invoke, result: ActivityResult) {
    if (result.resultCode != Activity.RESULT_OK) {
      invoke.resolve(JSObject())
      return
    }
    val uri = result.data?.data
    if (uri == null) {
      invoke.resolve(JSObject())
      return
    }
    var dir: File? = null
    try {
      dir = createIncomingDir()
      val name = sanitizeName(displayName(uri), "vault.sqlite3")
      val dest = uniqueFile(dir, name)
      copyUriToFile(uri, dest, MAX_VAULT_BYTES, "Vault file")
      val response = JSObject()
      response.put("path", dest.absolutePath)
      invoke.resolve(response)
    } catch (ex: Exception) {
      cleanupDir(dir)
      invoke.reject(ex.message ?: "Could not read selected vault file")
    }
  }

  @Command
  fun shareFile(invoke: Invoke) {
    try {
      val args = invoke.getArgs()
      val path = args.getString("path", null)
      if (path.isNullOrBlank()) {
        invoke.reject("Missing file path")
        return
      }
      val mime = args.getString("mime", null)?.takeIf { it.isNotBlank() }
        ?: "application/octet-stream"
      val title = args.getString("title", null)?.takeIf { it.isNotBlank() }
        ?: "Share tenant-evidence file"
      val canonical = File(path).canonicalFile
      val shareRoot = File(activity.cacheDir, "share").canonicalFile
      val sharePrefix = shareRoot.path + File.separator
      if (!canonical.path.startsWith(sharePrefix) || !canonical.isFile) {
        invoke.reject("Refusing to share a file outside the app share cache")
        return
      }
      val uri = FileProvider.getUriForFile(
        activity,
        "${activity.packageName}.fileprovider",
        canonical
      )
      val send = Intent(Intent.ACTION_SEND).apply {
        type = mime
        putExtra(Intent.EXTRA_STREAM, uri)
        clipData = ClipData.newUri(activity.contentResolver, canonical.name, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      val chooser = Intent.createChooser(send, title)
      chooser.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      activity.startActivity(chooser)
      invoke.resolve(JSObject())
    } catch (ex: Exception) {
      invoke.reject(ex.message ?: "Could not share file")
    }
  }

  companion object {
    private const val MAX_PHOTOS = 20
    private const val MAX_PHOTO_BYTES = 25L * 1024L * 1024L
    private const val MAX_VAULT_BYTES = 2L * 1024L * 1024L * 1024L
  }
}
