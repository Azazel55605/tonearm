package com.tonearm.player

import android.content.pm.PackageManager
import android.graphics.Color
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.webkit.WebView
import android.widget.Toast
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts

class MainActivity : TauriActivity() {
  private var tvRemote: TvRemote? = null
  private val musicFolder = registerForActivityResult(ActivityResultContracts.OpenDocumentTree(), DeviceFolders::complete)
  private val cardScanner = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
    MusicCards.scanResult(it.resultCode, it.data)
  }
  fun scanMusicCard() = cardScanner.launch(android.content.Intent(this, CardScannerActivity::class.java))
  private val playlistFile = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
    LibraryTools.documentResult(it.resultCode, it.data)
  }
  private val alerts = registerForActivityResult(ActivityResultContracts.RequestPermission(), LibraryTools::permissionResult)
  fun allowLibraryAlerts() = alerts.launch(android.Manifest.permission.POST_NOTIFICATIONS)
  fun choosePlaylist(intent: android.content.Intent) = playlistFile.launch(intent)
  private val bluetoothAccess = BluetoothAccess(this)
  private val localNetwork = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
    if (!granted) Toast.makeText(this, "To connect to a LAN server, allow Nearby devices in Tonearm’s app settings.", Toast.LENGTH_LONG).show()
  }

  internal val weatherLocation = WeatherLocation(this)

  override fun onCreate(savedInstanceState: Bundle?) {
    AudioBridge.attach(applicationContext)
    if (savedInstanceState == null) SceneShortcuts.accept(intent)
    if (savedInstanceState == null) MusicCards.accept(intent)
    volumeControlStream = AudioManager.STREAM_MUSIC
    // Start on the default surface until the saved appearance is loaded.
    val darkSurface = SystemBarStyle.dark(Color.TRANSPARENT)
    enableEdgeToEdge(statusBarStyle = darkSurface, navigationBarStyle = darkSurface)
    super.onCreate(savedInstanceState)
    AudioBridge.attachWindow(this)
    DeviceFolders.attach(musicFolder)
    bluetoothAccess.attach()
    if (Build.VERSION.SDK_INT >= 37 && savedInstanceState == null &&
        checkSelfPermission(android.Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED) {
      localNetwork.launch(android.Manifest.permission.ACCESS_LOCAL_NETWORK)
    }
  }
  override fun onNewIntent(intent: android.content.Intent) {
    super.onNewIntent(intent)
    SceneShortcuts.accept(intent)
    MusicCards.accept(intent)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webView.settings.setSupportZoom(false)
    webView.settings.builtInZoomControls = false
    webView.settings.displayZoomControls = false
    if (AudioBridge.television) {
      tvRemote?.dispose()
      tvRemote = TvRemote(this, webView)
    }
  }

  // The local music stream is pinned above. Handle a selected speaker first,
  // exactly once, even on devices which ignore the session's remote provider.
  override fun dispatchKeyEvent(event: KeyEvent): Boolean =
    PlaybackService.receiverKey(event) || tvRemote?.dispatch(event) == true || super.dispatchKeyEvent(event)

  override fun onResume() { super.onResume(); AndroidOutputs.foreground(true); DownloadService.foreground(applicationContext) }
  override fun onPause() { MusicCards.leave(this); AndroidOutputs.foreground(false); super.onPause() }

  override fun onDestroy() {
    tvRemote?.dispose()
    tvRemote = null
    if (isFinishing && !isChangingConfigurations) UsbAudio.cancelPending()
    AudioBridge.detachWindow(this)
    DeviceFolders.detach(musicFolder, isFinishing)
    if (isFinishing) LibraryTools.close()
    weatherLocation.cancel()
    bluetoothAccess.detach()
    super.onDestroy()
  }
}
