package org.rackforge.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbManager;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.media.midi.MidiDevice;
import android.media.midi.MidiDeviceInfo;
import android.media.midi.MidiInputPort;
import android.media.midi.MidiManager;
import android.media.midi.MidiOutputPort;
import android.media.midi.MidiReceiver;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.provider.OpenableColumns;
import android.provider.DocumentsContract;
import android.util.Log;
import android.webkit.JavascriptInterface;
import android.webkit.MimeTypeMap;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.view.View;
import android.view.ViewGroup;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.UUID;

import org.json.JSONObject;
import org.json.JSONArray;

public final class MainActivity extends Activity {
    static {
        System.loadLibrary("rackforge_android");
    }

    private static final int SAMPLE_RATE = 48_000;
    private static final int REQUEST_INSTALL_PLUGIN = 4101;
    private static final int REQUEST_SELECT_PLUGIN_RESOURCE = 4102;
    private static final int REQUEST_SELECT_CLIENT_RESOURCE = 4103;
    private static final int REQUEST_READ_TEXT_FILE = 4104;
    private static final int REQUEST_WRITE_TEXT_FILE = 4105;
    private static final int REQUEST_WEB_FILE_CHOOSER = 4106;
    private static final int REQUEST_SAVE_DOWNLOAD = 4107;
    private static final int MAX_DOWNLOAD_BYTES = 64 * 1024 * 1024;
    private static final long MAX_PLUGIN_BYTES = 512L * 1024L * 1024L;
    private static final long MAX_CLIENT_RESOURCE_BYTES = 2L * 1024L * 1024L * 1024L;
    private static final long CLIENT_RESOURCE_TTL_MS = 30L * 60L * 1000L;
    private static final String SHARED_UI_URL =
            "https://rackforge.local/rackforge/index.html";
    private static final String HOST_PROTOCOL = "rackforge.host@1";
    private static final String APP_HOST = "rackforge.local";
    /** The one instance Android plays; PLAY's chain hangs off it. */
    private static final String ANDROID_INSTANCE_ID = "android-main";
    /** What separates an instrument's instance from one effect of its chain. */
    private static final String CHAIN_INSTANCE_MARK = ".fx.";
    /** As many effects as the session API lets a chain hold. */
    private static final int MAX_PLAY_CHAIN_EFFECTS = 8;
    private static final String PLUGIN_HOST = "plugins.rackforge.local";
    private static volatile MainActivity activeActivity;
    private final String nativeHostToken = UUID.randomUUID().toString();
    private WebView webView;
    private Spinner audioOutputSpinner;
    private volatile boolean audioRunning;
    private volatile boolean activityResumed;
    private volatile int selectedAudioDeviceId;
    private String selectedAudioDeviceKey = "default";
    private int latencyMode;
    private int outputGainDb;
    private long lastObservedAudioXruns = -1;
    private long lastObservedRenderQueueUnderruns = -1;
    private long lastObservedEngineLockMisses = -1;
    private long lastObservedRenderErrors = -1;
    private long lastObservedMidiDroppedEvents = -1;
    private double lastObservedMaximumCallbackUs = -1;
    private boolean refreshingAudioOutputs;
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ExecutorService pluginParameterExecutor =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "rackforge-plugin-parameters");
                thread.setDaemon(true);
                return thread;
            });
    /** Rack previews, one after another in the order the editor sent them:
     *  the last sound chosen is the one left playing. */
    private final ExecutorService rackPreviewExecutor =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "rackforge-rack-preview");
                thread.setDaemon(true);
                return thread;
            });
    private final List<AudioOutputChoice> audioOutputChoices = new ArrayList<>();
    private final List<MidiDevice> openMidiDevices = new ArrayList<>();
    private final List<MidiOutputPort> openMidiPorts = new ArrayList<>();
    private final List<MidiInputPort> openMidiDestinations = new ArrayList<>();
    private final Map<MidiInputPort, Integer> openKeyLabDestinations = new LinkedHashMap<>();
    /** Where each source's package messages go: the device's own MIDI in. */
    private final Map<Integer, MidiInputPort> openControllerDestinations = new LinkedHashMap<>();
    /** Where each source's setup messages go, once its setup output is open. */
    private final Map<Integer, MidiInputPort> openSetupDestinations = new LinkedHashMap<>();
    /** The device each controller source belongs to, to find its setup output. */
    private final Map<Integer, OpenMidiDevice> controllerDevices = new LinkedHashMap<>();
    /**
     * Each device opened or being opened, by its MidiDeviceInfo id: a device
     * plugged in is opened alone and one pulled out is closed alone, so the
     * other keyboards keep playing, as on the other hosts.
     */
    private final Map<Integer, OpenMidiDevice> midiDevicesById = new LinkedHashMap<>();
    /** How many sources this connection registered: the first is primary. */
    private final AtomicInteger registeredMidiSources = new AtomicInteger();
    private AudioDeviceCallback audioDeviceCallback;
    private MidiManager.DeviceCallback midiDeviceCallback;
    private volatile int midiGeneration;
    private volatile long midiReconnectAttempts;
    private final AtomicInteger keyLabHeaderGeneration = new AtomicInteger();
    /** A header ask is pending: the moves until it runs share it. */
    private final AtomicBoolean parameterTouchScheduled = new AtomicBoolean();
    /** Long enough for the render thread to apply the link, short enough to
     *  follow a fader as it moves. */
    private static final long PARAMETER_TOUCH_HEADER_DELAY_MS = 40;
    /** Asks for a header after one move: about a third of a second, as the
     *  appliance's driver does. */
    private static final int PARAMETER_TOUCH_HEADER_ATTEMPTS = 8;
    private volatile boolean audioRecoveryInProgress;
    private ThermalMonitor thermalMonitor;
    private int thermalStatus = PowerManager.THERMAL_STATUS_NONE;
    private SharedPreferences preferences;
    private String currentPage = "play";
    private String currentSharedRoute = "/play";
    private volatile boolean engineStarting;
    private File pluginPackageRoot;
    private String pluginWebEntry;
    private String pluginConfigWebEntry;
    private String pluginWebSurface = "play";
    private String pendingResourceRequestId;
    private String pendingResourceId;
    private String pendingResourceKind;
    private boolean pendingResourceNativeHost;
    private String pendingClientResourceRequestId;
    private String pendingTextReadRequestId;
    private String pendingTextWriteRequestId;
    private String pendingTextWriteContent;
    // A page's <input type="file"> -- RackForge's own or a plugin's -- waiting
    // for the system file picker.
    private ValueCallback<Uri[]> pendingWebFileChooser;
    // A file a plugin page saves, waiting for the player to choose where.
    private byte[] pendingDownloadBytes;
    private String pendingDownloadName;
    private final Map<String, ClientResourceSelection> clientResourceSelections =
            new ConcurrentHashMap<>();
    private String activePluginName = "No plugin";
    private String activePluginVersion = "";
    private TextView activePluginLabel;
    private LinearLayout playToolbar;
    private TextView playContextLabel;
    private AlertDialog pluginPickerDialog;
    private final Runnable[] pendingControllerApply = new Runnable[1];
    private AlertDialog installedPluginsDialog;
    private android.graphics.Typeface displayTypeface;
    private volatile boolean sharedUiReady;
    private int sharedUiTopInsetPixels;
    private int sharedUiLeftInsetPixels;
    private int sharedUiRightInsetPixels;
    private int sharedUiBottomInsetPixels;
    private volatile boolean nativeSessionConnected;
    private long nativeSessionRevision;
    private long nextMidiLearnId = 1;
    private final Object midiLearnLock = new Object();
    private MidiLearnState midiLearn;
    private final Map<String, VirtualMidiClientState> virtualMidiClients =
            new ConcurrentHashMap<>();

    /** One monotonic availability timeline per engine generation. */
    private static final class StartupTimeline {
        private final String host;
        private final long startedAtMs = SystemClock.elapsedRealtime();
        private final StartupPhaseOrder order = new StartupPhaseOrder();

        StartupTimeline(String host) {
            this.host = host;
            Log.i("RackForge", "STARTUP_PHASE host=" + host
                    + " phase=starting elapsed_ms=0");
        }

        void advance(int phase) {
            if (!order.advance(phase)) return;
            Log.i("RackForge", "STARTUP_PHASE host=" + host
                    + " phase=" + StartupPhaseOrder.label(phase)
                    + " elapsed_ms="
                    + (SystemClock.elapsedRealtime() - startedAtMs));
        }
    }

    private static final class ClientResourceSelection {
        final File file;
        final String displayName;
        final long createdAtMs;

        ClientResourceSelection(File file, String displayName) {
            this.file = file;
            this.displayName = displayName;
            this.createdAtMs = System.currentTimeMillis();
        }
    }

    private static final class VirtualMidiClientState {
        final Set<Integer> notes = new HashSet<>();
        final Set<Integer> channels = new HashSet<>();
    }

    private static final class MidiSourceIdentity {
        final String id;
        final String name;

        MidiSourceIdentity(String id, String name) {
            this.id = id;
            this.name = name;
        }
    }

    private static final class MidiLearnState {
        final long id;
        JSONObject candidate;

        MidiLearnState(long id) {
            this.id = id;
        }
    }

    private static native String installPluginFile(String archivePath, String storeRoot);
    private static native String installBundledPluginFile(String archivePath, String storeRoot);
    private static native void cancelPluginInstall();
    private static native String inspectPluginFile(String archivePath, String storeRoot);
    private static native String installedPlugins(String storeRoot);
    private static native String uninstallPlugin(String pluginId, String storeRoot,
            String dataRoot, boolean deletePresets, boolean deletePluginData);
    private static native boolean activateInstalledPlugin(String packageRoot, String storeRoot, String dataRoot);
    private static native boolean setInstalledPluginEnabled(String pluginId, String storeRoot,
            boolean enabled);
    private static native int deactivateInstalledPlugin(String pluginId, String storeRoot);
    private static native String pluginPackageRoot();
    private static native String pluginWebEntry();
    private static native String pluginWebContext();
    private static native String outputMeterSnapshot();
    private static native boolean selectPluginSound(String soundId);
    private static native String setPlayChain(String chainJson, String storeRoot);
    private static native String playChain();
    private static native boolean selectChainSound(String instanceId, String soundId);
    private static native boolean restorePluginSound(String soundId);
    private static native String pluginProgramCommand(String method, String paramsJson);
    private static native String pluginParameterCommand(String method, String paramsJson);
    private static native String pluginStateCommand(String method, String paramsJson);
    private static native int loadPluginResource(String resourceId, String filePath);
    private static native String importPluginResourceArchive(
            String importerId, String archivePath, String resourceRoot);
    private static native void sendMidiMessage(int status, int data1, int data2, int length);
    private static native void sendMidiMessageFromSource(
            int sourceKey, int status, int data1, int data2, int length);
    private static native void resetMidiSources();
    private static native int registerMidiSource(
            String sourceId, String displayName, boolean primary, String controllerId);
    private static native boolean replaceParameterLinks(String linksJson);
    private static native String controllerSessionCommand(String dataRoot, String requestJson);
    private static native String performanceCommand(String dataRoot, String requestJson,
            String packageRootsJson);
    private static native String liveCommand(String dataRoot, String commandJson);
    private static native boolean loadControllerMaps(String dataRoot, String pluginStoreRoot,
            String controllerStoreRoot);
    private static native boolean identifyMidiSource(int sourceKey, byte[] reply);
    private static native String midiSourceConnectPlan(int sourceKey);
    private static native int midiSetupPort(int sourceKey, String portNamesJson);
    private static native void midiSourceDisconnected(int sourceKey);
    private static native String controllerAllowOutput(String storeRoot, String controllerId,
            boolean allow);
    private static native void releaseMidiNotes();
    private static native String keyLabAcquirePlan();
    private static native String keyLabRestorePlan();
    private static native boolean keyLabMatchesUsbDevice(int vendorId, int productId);
    private static native boolean keyLabMatchesProductName(String name);
    private static native boolean keyLabMatchesEndpointName(String name);
    private static native String keyLabHandleMidi(int status, int data1, int data2);
    private static native String keyLabParameterTouch();
    private static native String keyLabPollLongPress();
    private static native boolean keyLabSyncPlugins(String storeRoot);
    private static native boolean ensurePerformanceLibrary(String dataRoot);
    private static native boolean keyLabSyncActivePlugin();
    private static native boolean keyLabSyncActiveMode(String mode);
    private static native String keyLabRenderPlan();
    private static native void keyLabInvalidateDisplay();
    private static native String ensureBundledControllers(String storeRoot);
    private static native String controllerCatalog(String storeRoot);
    private static native String controllerApplySettings(String storeRoot, String controllerId, String valuesJson);
    private static native String controllerInstallDirectory(String storeRoot, String packageDir);
    private static native boolean startNativeAudio(int deviceId, int latencyMode);
    private static native void setNativeOutputGain(int gainDb);
    private static native boolean setNativeMasterLevel(int level);
    private static native int nativeMasterLevel();
    private static native boolean setNativeMasterPan(int pan);
    private static native int nativeMasterPan();
    static native void stopNativeAudio();
    private static native String nativeAudioStatus();
    private static native boolean growNativeAudioBuffer();
    private static native int pollNativeAudioError();

    private final Runnable audioHealthPoll = new Runnable() {
        @Override public void run() {
            if (audioRunning) {
                int error = pollNativeAudioError();
                if (error != 0) {
                    recoverAudioStream(error);
                } else {
                    stabilizeAudioBufferAfterXrun();
                }
            }
            mainHandler.postDelayed(this, 1_000);
        }
    };

    private final Runnable midiReconnect = () -> {
        if (!audioRunning || engineStarting) return;
        // Only what changed: a device gone is closed, a new one opened, and
        // the keyboards still there keep playing.
        closeVanishedMidiDevices();
        openMidiInputs();
        midiReconnectAttempts++;
        if ("live".equals(currentPage)) showLive();
        else if ("diagnostics".equals(currentPage)) renderDiagnostics();
    };

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        activeActivity = this;
        configureSystemBarBackdrop();
        preferences = getSharedPreferences("rackforge-settings", MODE_PRIVATE);
        currentPage = "live".equals(preferences.getString("session.active_mode", "play"))
                ? "live" : "play";
        currentSharedRoute = "live".equals(currentPage) ? "/live" : "/play";
        selectedAudioDeviceKey = preferences.getString("audio.output", "default");
        // 256 samples, RackForge's buffer on every platform: its render-ahead
        // queue absorbs measured portable WASM CPU spikes. 128 is the tighter
        // choice, 512 the safer.
        latencyMode = preferences.getInt("audio.latency", 1);
        outputGainDb = preferences.getInt("audio.gain_db", 0);
        if (!setNativeMasterLevel(preferences.getInt("session.master_level", 1000))) {
            preferences.edit().remove("session.master_level").apply();
            setNativeMasterLevel(1000);
        }
        if (!setNativeMasterPan(preferences.getInt("session.master_pan", 0))) {
            preferences.edit().remove("session.master_pan").apply();
            setNativeMasterPan(0);
        }
        setNativeOutputGain(outputGainDb);
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            WebView.setWebContentsDebuggingEnabled(true);
        }
        webView = new WebView(this);
        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        // Plugin panels persist user presets in localStorage; with DOM
        // storage disabled the mere ACCESS throws SecurityError and a
        // panel's module dies before it can even say hello -- the eternal
        // "Connecting to RackForge".
        settings.setDomStorageEnabled(true);
        // An app, not a page: a pinch or a double tap must not zoom the
        // controls away. The interface also fixes its own viewport scale.
        settings.setSupportZoom(false);
        settings.setBuiltInZoomControls(false);
        settings.setDisplayZoomControls(false);
        webView.setBackgroundColor(0xFF050F16);
        // Chromium emits its own long-press vibration for selection/context
        // gestures. RackForge owns those gestures, so keep native automatic
        // haptics disabled and trigger only deliberate UI feedback below.
        webView.setHapticFeedbackEnabled(false);
        webView.addJavascriptInterface(new PluginWebBridge(), "RackForgeAndroid");
        webView.addJavascriptInterface(new NativeHostBridge(), "RackForgeNativeHost");
        webView.setWebViewClient(pluginWebViewClient());
        webView.setWebChromeClient(fileChoosingChromeClient());
        webView.setOnTouchListener((view, event) -> {
            int action = event.getActionMasked();
            if (action == MotionEvent.ACTION_UP
                    || action == MotionEvent.ACTION_CANCEL
                    || action == MotionEvent.ACTION_OUTSIDE) {
                notifySharedUiTouchEnded();
            }
            return false;
        });
        webView.setOnApplyWindowInsetsListener((view, insets) -> {
            updateSharedUiSystemInsets(insets);
            return insets;
        });

        audioOutputSpinner = new Spinner(this);

        setContentView(webView);
        refreshAudioOutputs();
        registerAudioDeviceUpdates();
        registerMidiDeviceUpdates();
        registerThermalMonitoring();
        mainHandler.post(audioHealthPoll);
        webView.loadUrl(SHARED_UI_URL);
        startEngine();
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        boolean handled = super.dispatchTouchEvent(event);
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_UP
                || action == MotionEvent.ACTION_CANCEL
                || action == MotionEvent.ACTION_OUTSIDE) {
            notifySharedUiTouchEnded();
        }
        return handled;
    }

    private void notifySharedUiTouchEnded() {
        WebView activeWebView = webView;
        if (activeWebView == null) return;
        activeWebView.post(() -> activeWebView.evaluateJavascript(
                "window.dispatchEvent(new Event('rackforge:native-touch-end'))",
                null));
    }

    private void configureSystemBarBackdrop() {
        Window window = getWindow();
        window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false);
        } else {
            window.getDecorView().setSystemUiVisibility(
                    View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
        window.setStatusBarColor(Color.TRANSPARENT);
        window.setNavigationBarColor(Color.TRANSPARENT);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            window.setNavigationBarDividerColor(Color.TRANSPARENT);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.setStatusBarContrastEnforced(false);
            window.setNavigationBarContrastEnforced(false);
        }
        GradientDrawable backdrop = new GradientDrawable(
                GradientDrawable.Orientation.TL_BR,
                new int[] {0xFF04090F, 0xFF07121B, 0xFF050C13});
        window.getDecorView().setBackground(backdrop);
    }

    @Override
    protected void onResume() {
        super.onResume();
        activityResumed = true;
        refreshAudioOutputs();
        scheduleMidiReconnect();
        // A system document picker temporarily pauses the Activity. Navigating while its
        // native request is pending would unmount CONFIG and discard the plugin promise
        // which must consume the selected document.
        if (pendingResourceRequestId == null && pendingClientResourceRequestId == null) {
            restoreVisiblePage();
        }
    }

    @Override
    protected void onPause() {
        activityResumed = false;
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        activityResumed = false;
        releaseAllVirtualMidi();
        // Restore LITTLE while Android still owns every MIDI destination.
        // Audio and the foreground service are stopped only afterwards.
        closeMidi();
        audioRunning = false;
        stopNativeAudio();
        stopService(new Intent(this, AudioEngineService.class));
        mainHandler.removeCallbacksAndMessages(null);
        pluginParameterExecutor.shutdownNow();
        AudioManager audioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        if (audioDeviceCallback != null) audioManager.unregisterAudioDeviceCallback(audioDeviceCallback);
        MidiManager midiManager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (midiManager != null && midiDeviceCallback != null) {
            midiManager.unregisterDeviceCallback(midiDeviceCallback);
        }
        if (thermalMonitor != null) thermalMonitor.stop();
        webView.destroy();
        if (activeActivity == this) activeActivity = null;
        super.onDestroy();
    }

    static void releaseControllerHardware() {
        MainActivity activity = activeActivity;
        if (activity != null) activity.closeMidi();
    }

    static String qualificationSnapshot() {
        MainActivity activity = activeActivity;
        if (activity == null) {
            return "{\"ready\":false,\"error\":\"RackForge activity is not active\"}";
        }
        try {
            int openMidiDeviceCount;
            int openMidiPortCount;
            synchronized (activity.openMidiDevices) {
                openMidiDeviceCount = activity.openMidiDevices.size();
            }
            synchronized (activity.openMidiPorts) {
                openMidiPortCount = activity.openMidiPorts.size();
            }
            return activity.sharedDiagnostics()
                    .put("ready", true)
                    .put("activity_resumed", activity.activityResumed)
                    .put("audio_recovery_in_progress", activity.audioRecoveryInProgress)
                    .put("midi_generation", activity.midiGeneration)
                    .put("midi_reconnect_attempts", activity.midiReconnectAttempts)
                    .put("open_midi_devices", openMidiDeviceCount)
                    .put("open_midi_ports", openMidiPortCount)
                    .put("thermal_status", activity.thermalStatus)
                    .toString();
        } catch (Throwable error) {
            return "{\"ready\":false,\"error\":"
                    + JSONObject.quote(error.toString()) + "}";
        }
    }

    static boolean qualificationMidiPulse(int note, int velocity, long durationMs) {
        MainActivity activity = activeActivity;
        if (activity == null || !activity.audioRunning) return false;
        int safeNote = Math.max(0, Math.min(127, note));
        int safeVelocity = Math.max(1, Math.min(127, velocity));
        long safeDuration = Math.max(20L, Math.min(2_000L, durationMs));
        sendMidiMessage(0x90, safeNote, safeVelocity, 3);
        activity.mainHandler.postDelayed(
                () -> sendMidiMessage(0x80, safeNote, 0, 3), safeDuration);
        return true;
    }

    private WebViewClient pluginWebViewClient() {
        return new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                String host = request.getUrl().getHost();
                return !APP_HOST.equals(host) && !PLUGIN_HOST.equals(host);
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                String path = request.getUrl().getPath();
                String host = request.getUrl().getHost();
                if (path == null) {
                    return null;
                }
                if (APP_HOST.equals(host)) {
                    if (path.equals("/") || path.equals("/rackforge")
                            || path.equals("/rackforge/index.html")) {
                        return applicationShellAsset();
                    }
                    if (path.startsWith("/rackforge/")) {
                        return applicationAsset(path.substring(1));
                    }
                    // The plugin kit and the scrollbar sheet are injected
                    // into plugin frames from the Web UI's root.
                    if (path.startsWith("/assets/") || path.startsWith("/brand/")
                            || path.startsWith("/rackforge-plugin-kit/")) {
                        return applicationAsset("rackforge" + path);
                    }
                    if (path.equals("/favicon.svg") || path.equals("/favicon.ico")
                            || path.equals("/site.webmanifest")
                            || path.equals("/rackforge-scrollbars.css")) {
                        return applicationAsset("rackforge" + path);
                    }
                    if (path.startsWith("/plugin-assets/")) {
                        String remainder = path.substring("/plugin-assets/".length());
                        int separator = remainder.indexOf('/');
                        if (separator < 1 || separator == remainder.length() - 1) {
                            return emptyWebResponse(404, "Not Found");
                        }
                        String pluginId = remainder.substring(0, separator);
                        String relative = remainder.substring(separator + 1);
                        try {
                            File root = installedPluginRoot(pluginId);
                            return root == null
                                    ? emptyWebResponse(404, "Not Found")
                                    : pluginAsset(root, relative);
                        } catch (Exception error) {
                            Log.e("RackForge", "Could not serve plugin Web asset", error);
                            return emptyWebResponse(500, "Internal Server Error");
                        }
                    }
                    if (!path.startsWith("/plugin/") || pluginPackageRoot == null) {
                        return null;
                    }
                    return pluginAsset(pluginPackageRoot,
                            path.substring("/plugin/".length()));
                }
                if (!PLUGIN_HOST.equals(host)) return null;
                String remainder = path.startsWith("/") ? path.substring(1) : path;
                int separator = remainder.indexOf('/');
                if (separator < 1 || separator == remainder.length() - 1) {
                    return emptyWebResponse(404, "Not Found");
                }
                String pluginId = remainder.substring(0, separator);
                String relative = remainder.substring(separator + 1);
                try {
                    File root = installedPluginRoot(pluginId);
                    return root == null
                            ? emptyWebResponse(404, "Not Found")
                            : pluginAsset(root, relative);
                } catch (Exception error) {
                    Log.e("RackForge", "Could not serve plugin Web asset", error);
                    return emptyWebResponse(500, "Internal Server Error");
                }
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                if (url.startsWith("https://rackforge.local/plugin/")) {
                    view.scrollTo(0, 0);
                    injectPluginBridge();
                } else if (url.startsWith("https://rackforge.local/rackforge/")) {
                    sharedUiReady = true;
                    applySharedUiSystemInsetsToPage();
                    emitSessionSnapshot();
                }
            }
        };
    }

    private void updateSharedUiSystemInsets(WindowInsets insets) {
        int topPixels;
        int rightPixels;
        int bottomPixels;
        int leftPixels;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            android.graphics.Insets systemBars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            topPixels = systemBars.top;
            rightPixels = systemBars.right;
            bottomPixels = systemBars.bottom;
            leftPixels = systemBars.left;
        } else {
            topPixels = insets.getSystemWindowInsetTop();
            rightPixels = insets.getSystemWindowInsetRight();
            bottomPixels = insets.getSystemWindowInsetBottom();
            leftPixels = insets.getSystemWindowInsetLeft();
        }
        if (topPixels == sharedUiTopInsetPixels
                && rightPixels == sharedUiRightInsetPixels
                && bottomPixels == sharedUiBottomInsetPixels
                && leftPixels == sharedUiLeftInsetPixels) {
            applySharedUiSystemInsetsToPage();
            return;
        }
        sharedUiTopInsetPixels = topPixels;
        sharedUiRightInsetPixels = rightPixels;
        sharedUiBottomInsetPixels = bottomPixels;
        sharedUiLeftInsetPixels = leftPixels;
        applySharedUiSystemInsetsToPage();
    }

    private void applySharedUiSystemInsetsToPage() {
        float density = getResources().getDisplayMetrics().density;
        int topCssPixels = cssPixels(sharedUiTopInsetPixels, density);
        int rightCssPixels = cssPixels(sharedUiRightInsetPixels, density);
        int bottomCssPixels = cssPixels(sharedUiBottomInsetPixels, density);
        int leftCssPixels = cssPixels(sharedUiLeftInsetPixels, density);
        Log.d("RackForge", "Safe viewport CSS px: top=" + topCssPixels
                + " right=" + rightCssPixels + " bottom=" + bottomCssPixels
                + " left=" + leftCssPixels);
        String script = "document.documentElement.style.setProperty('--rackforge-system-top-inset','"
                + topCssPixels + "px');"
                + "document.documentElement.style.setProperty('--rackforge-system-right-inset','"
                + rightCssPixels + "px');"
                + "document.documentElement.style.setProperty('--rackforge-system-bottom-inset','"
                + bottomCssPixels + "px');"
                + "document.documentElement.style.setProperty('--rackforge-system-left-inset','"
                + leftCssPixels + "px');";
        webView.evaluateJavascript(script, null);
    }

    private static int cssPixels(int physicalPixels, float density) {
        return Math.max(0, density > 0
                ? (int) Math.ceil(physicalPixels / density) : physicalPixels);
    }

    private WebResourceResponse applicationAsset(String assetPath) {
        try {
            return new WebResourceResponse(mimeType(assetPath), "UTF-8",
                    getAssets().open(assetPath));
        } catch (Exception error) {
            Log.e("RackForge", "Could not serve application asset " + assetPath, error);
            return emptyWebResponse(404, "Not Found");
        }
    }

    private WebResourceResponse applicationShellAsset() {
        try (InputStream input = getAssets().open("rackforge/index.html")) {
            String html = new String(input.readAllBytes(), StandardCharsets.UTF_8);
            String bootstrap = "<script>window.__RACKFORGE_NATIVE_HOST_TOKEN__="
                    + JSONObject.quote(nativeHostToken) + ";</script>";
            html = html.replace("<head>", "<head>" + bootstrap);
            return new WebResourceResponse("text/html", "UTF-8",
                    new java.io.ByteArrayInputStream(html.getBytes(StandardCharsets.UTF_8)));
        } catch (Exception error) {
            Log.e("RackForge", "Could not serve RackForge application shell", error);
            return emptyWebResponse(500, "Internal Server Error");
        }
    }

    /**
     * Where each installed plugin's package lives, for serving its Web assets.
     *
     * Every banner, icon, script and sample a plugin page asks for is resolved
     * here. Reading the catalogue opens every installed package -- manifest,
     * and each branding image read and validated -- so doing it per request
     * made opening the plugin list or a plugin's page wait on dozens of full
     * store scans. The map is kept until an install or uninstall changes which
     * directory a plugin lives in; a root that has since disappeared is read
     * again rather than trusted.
     */
    private final Object pluginRootsLock = new Object();
    private Map<String, File> pluginRoots;

    private File installedPluginRoot(String pluginId) throws Exception {
        synchronized (pluginRootsLock) {
            boolean fresh = false;
            if (pluginRoots == null) {
                pluginRoots = readPluginRoots();
                fresh = true;
            }
            File root = pluginRoots.get(pluginId);
            if (!fresh && (root == null || !root.isDirectory())) {
                pluginRoots = readPluginRoots();
                root = pluginRoots.get(pluginId);
            }
            return root;
        }
    }

    private Map<String, File> readPluginRoots() throws Exception {
        JSONArray installed = new JSONObject(
                installedPlugins(pluginStoreRoot().getAbsolutePath()))
                .getJSONArray("plugins");
        Map<String, File> roots = new java.util.HashMap<>();
        for (int index = 0; index < installed.length(); index++) {
            JSONObject plugin = installed.getJSONObject(index);
            String packageRoot = plugin.optString("package_root", "");
            if (usableOnAndroid(plugin) && !packageRoot.isBlank()) {
                roots.put(plugin.optString("plugin_id"), new File(packageRoot));
            }
        }
        return roots;
    }

    private void forgetPluginRoots() {
        synchronized (pluginRootsLock) {
            pluginRoots = null;
        }
    }

    /** Installs a package; the plugin may now live in a different directory. */
    private String installPluginPackage(String archivePath, String storeRoot) {
        try {
            return installPluginFile(archivePath, storeRoot);
        } finally {
            forgetPluginRoots();
        }
    }

    /**
     * Installs a package from the official set this APK carries: it may correct a same-version
     * copy, and its record says official, which lets it run its native build.
     */
    private String installBundledPluginPackage(String archivePath, String storeRoot) {
        try {
            return installBundledPluginFile(archivePath, storeRoot);
        } finally {
            forgetPluginRoots();
        }
    }

    private String uninstallPluginPackage(String pluginId, String storeRoot, String dataRoot,
            boolean deletePresets, boolean deletePluginData) {
        try {
            return uninstallPlugin(pluginId, storeRoot, dataRoot, deletePresets, deletePluginData);
        } finally {
            forgetPluginRoots();
        }
    }

    private static WebResourceResponse pluginAsset(File packageRoot, String relative) {
        try {
            File root = packageRoot.getCanonicalFile();
            File asset = new File(root, relative).getCanonicalFile();
            if (!asset.getPath().startsWith(root.getPath() + File.separator)
                    || !asset.isFile()) {
                return emptyWebResponse(404, "Not Found");
            }
            Map<String, String> headers = new LinkedHashMap<>();
            headers.put("Cache-Control", "no-store");
            return new WebResourceResponse(mimeType(asset.getName()), null,
                    200, "OK", headers, new FileInputStream(asset));
        } catch (Exception error) {
            Log.e("RackForge", "Could not serve plugin Web asset", error);
            return emptyWebResponse(500, "Internal Server Error");
        }
    }

    private static WebResourceResponse emptyWebResponse(int status, String reason) {
        return new WebResourceResponse("text/plain", "UTF-8", status, reason,
                java.util.Collections.emptyMap(),
                new java.io.ByteArrayInputStream(new byte[0]));
    }

    private static String mimeType(String name) {
        String extension = MimeTypeMap.getFileExtensionFromUrl(name);
        String mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        if (mime != null) return mime;
        if (name.endsWith(".js")) return "text/javascript";
        if (name.endsWith(".json")) return "application/json";
        if (name.endsWith(".svg")) return "image/svg+xml";
        return "application/octet-stream";
    }

    private void injectPluginBridge() {
        // Two subtleties, both learned from a panel stuck on "Connecting":
        // the page announces itself with kind='ready' and the host must
        // answer with the context AGAIN (the injection and the page's
        // listener race, and whoever speaks first into a deaf room needs a
        // second chance), and targetOrigin must be '*' because the WebView's
        // scheme can make window.location.origin opaque, which turns
        // postMessage into a silent no-op.
        String script = "(function(){"
                + "window.__rackforgeContext=" + currentPluginWebContext() + ";"
                + "if(!window.__rackforgeAndroidBridge){"
                + "window.__rackforgeAndroidBridge=true;"
                + "window.addEventListener('message',function(event){"
                + "var data=event.data;"
                + "if(!data||data.protocol!=='rackforge.plugin.web@1')return;"
                + "if(data.kind==='request'){"
                + "RackForgeAndroid.postMessage(JSON.stringify(data));"
                + "}else if(data.kind==='ready'){"
                + "window.postMessage(window.__rackforgeContext,'*');"
                + "}});"
                + "}"
                + "window.postMessage(window.__rackforgeContext,'*');"
                + "})();";
        webView.evaluateJavascript(script, null);
    }

    private void sendPluginMessage(String json) {
        webView.evaluateJavascript(
                "window.postMessage(" + json + ",'*');", null);
    }

    private final class PluginWebBridge {
        /**
         * A file a plugin page saves for the player: the WebView downloads
         * nothing a page makes itself (a blob: or data: link), so the plugin
         * kit hands it over here, and the system's own dialog asks where.
         */
        @JavascriptInterface
        public void saveDownload(String fileName, String mediaType, String base64) {
            final byte[] bytes;
            try {
                if (base64 == null || base64.length() > (MAX_DOWNLOAD_BYTES / 3 + 1) * 4) {
                    throw new IllegalArgumentException("The file is too large to save.");
                }
                bytes = android.util.Base64.decode(base64, android.util.Base64.DEFAULT);
            } catch (Throwable error) {
                runOnUiThread(() -> Toast.makeText(MainActivity.this,
                        "Could not save the file.", Toast.LENGTH_LONG).show());
                return;
            }
            String name = safeDownloadName(fileName);
            String type = mediaType == null || mediaType.isEmpty()
                    ? "application/octet-stream" : mediaType;
            runOnUiThread(() -> chooseDownloadDestination(name, type, bytes));
        }

        @JavascriptInterface
        public void postMessage(String payload) {
            try {
                JSONObject request = new JSONObject(payload);
                if (!"request".equals(request.optString("kind"))) return;
                String requestId = request.getString("request_id");
                String method = request.optString("method");
                if ("plugin.select_resource".equals(method)) {
                    String resourceId = request.getJSONObject("params").getString("resource_id");
                    if (!"config".equals(pluginWebSurface) || pluginResourceKind(resourceId) == null) {
                        respondToPlugin(requestId, false, "Resource is not available to this surface.");
                        return;
                    }
                    runOnUiThread(() -> choosePluginResource(requestId, resourceId, false));
                    return;
                }
                if ("plugin.resource_bindings".equals(method)) {
                    if (!"config".equals(pluginWebSurface) && !"play".equals(pluginWebSurface)) {
                        respondToPlugin(requestId, false, "Resource bindings require PLAY or CONFIG.");
                        return;
                    }
                    respondToPlugin(requestId, true, null, pluginResourceBindings());
                    return;
                }
                if ("plugin.resource_status".equals(method)) {
                    if (!"config".equals(pluginWebSurface)) {
                        respondToPlugin(requestId, false, "Resource status requires CONFIG.");
                        return;
                    }
                    respondToPlugin(requestId, true, null, pluginResourceStatus());
                    return;
                }
                if ("plugin.resource_entries".equals(method)) {
                    if (!"config".equals(pluginWebSurface)) {
                        respondToPlugin(requestId, false, "Resource browsing requires CONFIG.");
                        return;
                    }
                    JSONObject params = request.getJSONObject("params");
                    String grantId = params.getString("grant_id");
                    String parentId = params.isNull("parent_id") ? null : params.optString("parent_id", null);
                    new Thread(() -> {
                        try {
                            JSONArray entries = pluginResourceEntries(grantId, parentId);
                            runOnUiThread(() -> respondToPlugin(requestId, true, null, entries));
                        } catch (Throwable error) {
                            Log.e("RackForge", "Could not browse plugin resource", error);
                            runOnUiThread(() -> respondToPlugin(requestId, false,
                                    error.getMessage() == null ? error.toString() : error.getMessage()));
                        }
                    }, "rackforge-resource-browser").start();
                    return;
                }
                if ("plugin.load_resource".equals(method)
                        || "plugin.install_resource".equals(method)
                        || "plugin.activate_resource".equals(method)) {
                    boolean configOperation = "config".equals(pluginWebSurface)
                            && ("plugin.load_resource".equals(method)
                                || "plugin.install_resource".equals(method));
                    boolean playActivation = "play".equals(pluginWebSurface)
                            && "plugin.activate_resource".equals(method);
                    if (!configOperation && !playActivation) {
                        respondToPlugin(requestId, false,
                                "Resource loading is not available to this surface.");
                        return;
                    }
                    JSONObject params = request.getJSONObject("params");
                    String targetResourceId = params.getString("target_resource_id");
                    if (!"file".equals(pluginResourceKind(targetResourceId))) {
                        respondToPlugin(requestId, false, "Target is not a declared file resource.");
                        return;
                    }
                    new Thread(() -> {
                        try {
                            JSONObject result = loadGrantedPluginResource(params);
                            runOnUiThread(() -> respondToPlugin(requestId, true, null, result));
                        } catch (Throwable error) {
                            Log.e("RackForge", "Could not load plugin resource", error);
                            runOnUiThread(() -> respondToPlugin(requestId, false,
                                    error.getMessage() == null ? error.toString() : error.getMessage()));
                        }
                    }, "rackforge-resource-loader").start();
                    return;
                }
                if (isPluginProgramMethod(method)) {
                    JSONObject params = request.optJSONObject("params");
                    String paramsJson = params == null ? "{}" : params.toString();
                    new Thread(() -> {
                        try {
                            String updatedContext = pluginProgramCommand(method, paramsJson);
                            if (updatedContext == null || updatedContext.isBlank()) {
                                throw new IllegalStateException(
                                        "Portable runtime did not return the updated program context");
                            }
                            runOnUiThread(() -> {
                                respondToPlugin(requestId, true, null);
                                sendPluginMessage(updatedContext);
                                if ("plugin.save_program".equals(method)
                                        || "plugin.cancel_program".equals(method)) {
                                    rememberActivePluginSound();
                                    keyLabSyncActivePlugin();
                                    refreshKeyLabDisplay();
                                }
                            });
                        } catch (Throwable error) {
                            Log.e("RackForge", "Plugin program command failed", error);
                            runOnUiThread(() -> respondToPlugin(requestId, false,
                                    error.getMessage() == null ? error.toString() : error.getMessage()));
                        }
                    }, "rackforge-program-editor").start();
                    return;
                }
                if ("plugin.parameters".equals(method)
                        || "plugin.set_parameter".equals(method)) {
                    JSONObject params = request.optJSONObject("params");
                    if (params == null) params = new JSONObject();
                    params.put("instance_id", "android-main");
                    final JSONObject commandParams = params;
                    final String command = "plugin.parameters".equals(method)
                            ? "plugin_parameters" : "set_plugin_parameter";
                    pluginParameterExecutor.execute(() -> {
                        try {
                            JSONObject result = new JSONObject(pluginParameterCommand(
                                    command, commandParams.toString()));
                            runOnUiThread(() -> respondToPlugin(
                                    requestId, true, null, result));
                        } catch (Throwable error) {
                            Log.e("RackForge", "Plugin parameter command failed", error);
                            runOnUiThread(() -> respondToPlugin(requestId, false,
                                    errorMessage(error)));
                        }
                    });
                    return;
                }
                if (!"plugin.select_sound".equals(method)) {
                    respondToPlugin(requestId, false, "Method is not available on Android.");
                    return;
                }
                String soundId = request.getJSONObject("params").getString("sound_id");
                new Thread(() -> {
                    try {
                        if (!selectPluginSound(soundId)) {
                            throw new IllegalStateException("The plugin rejected the selected sound");
                        }
                        rememberActivePluginSound();
                        if (!keyLabSyncActivePlugin()) {
                            throw new IllegalStateException("The controller did not accept the selected sound");
                        }
                        refreshKeyLabDisplay();
                        Log.i("RackForge", "Selected plugin sound " + soundId);
                        runOnUiThread(() -> {
                            respondToPlugin(requestId, true, null);
                            sendPluginMessage(currentPluginWebContext());
                        });
                    } catch (Throwable error) {
                        Log.e("RackForge", "Plugin Web command failed", error);
                        runOnUiThread(() -> respondToPlugin(requestId, false, error.getMessage()));
                    }
                }, "rackforge-plugin-web-command").start();
            } catch (Throwable error) {
                Log.e("RackForge", "Invalid plugin Web message", error);
            }
        }
    }

    private final class NativeHostBridge {
        @JavascriptInterface
        public void postMessage(String payload) {
            try {
                JSONObject request = new JSONObject(payload);
                if (!HOST_PROTOCOL.equals(request.optString("protocol"))
                        || !"request".equals(request.optString("kind"))) return;
                String requestId = request.getString("request_id");
                if (!nativeHostToken.equals(request.optString("token"))) {
                    respondNativeHost(requestId, false, 403,
                            "RackForge native host authentication failed.", null);
                    return;
                }
                String method = request.getString("method");
                JSONObject decodedParams = request.optJSONObject("params");
                final JSONObject params = decodedParams == null ? new JSONObject() : decodedParams;
                switch (method) {
                    case "http.request" -> handleNativeHttpRequest(requestId, params);
                    case "session.connect" -> runOnUiThread(() -> {
                        nativeSessionConnected = true;
                        respondNativeHost(requestId, true, 200, null, new JSONObject());
                        emitNativeSessionEvent("open", null);
                        emitSessionSnapshot();
                    });
                    case "session.send" -> {
                        String sessionPayload = params.getString("payload");
                        respondNativeHost(requestId, true, 200, null, new JSONObject());
                        handleSharedSessionPayload(sessionPayload);
                    }
                    case "session.close" -> runOnUiThread(() -> {
                        nativeSessionConnected = false;
                        releaseAllVirtualMidi();
                        respondNativeHost(requestId, true, 200, null, new JSONObject());
                    });
                    case "ui.haptic" -> runOnUiThread(() -> {
                        String style = params.optString("style", "tap");
                        int feedback = "confirm".equals(style) && Build.VERSION.SDK_INT >= 30
                                ? HapticFeedbackConstants.CONFIRM
                                : HapticFeedbackConstants.VIRTUAL_KEY;
                        boolean performed = webView.performHapticFeedback(
                                feedback,
                                HapticFeedbackConstants.FLAG_IGNORE_VIEW_SETTING);
                        respondNativeHost(requestId, true, 200, null, performed);
                    });
                    case "ui.route" -> runOnUiThread(() -> {
                        rememberSharedUiRoute(params.optString("path", ""));
                        respondNativeHost(requestId, true, 200, null, new JSONObject());
                    });
                    case "resource.pick" -> runOnUiThread(
                            () -> chooseClientResource(requestId, params));
                    case "resource.read_text" -> runOnUiThread(
                            () -> chooseTextFile(requestId));
                    case "resource.write_text" -> runOnUiThread(
                            () -> chooseTextFileDestination(requestId, params));
                    case "resource.bind" -> runOnUiThread(
                            () -> chooseNativePluginResource(requestId, params));
                    case "plugin.select_sound" -> selectNativePluginSound(requestId, params);
                    default -> respondNativeHost(requestId, false, 404,
                            "RackForge Android does not expose " + method + ".", null);
                }
            } catch (Throwable error) {
                Log.e("RackForge", "Invalid native host request", error);
            }
        }
    }

    private void handleNativeHttpRequest(String requestId, JSONObject params) {
        new Thread(() -> {
            try {
                String path = params.getString("path");
                String method = params.optString("method", "GET").toUpperCase(Locale.ROOT);
                Object result;
                if ("GET".equals(method) && "/api/v1/auth/status".equals(path)) {
                    result = new JSONObject()
                            .put("status", "ok")
                            .put("pin_managed", false)
                            .put("requires_pin", false)
                            .put("unlocked", true)
                            .put("pin_state", "set")
                            .put("pin_digits", 4)
                            .put("locked_for", 0);
                } else if (("GET".equals(method) || "PUT".equals(method))
                        && "/api/v1/host/audio".equals(path)) {
                    JSONObject body = "PUT".equals(method)
                            ? requestBody(params) : null;
                    runOnUiThread(() -> {
                        try {
                            if (body != null) applyAndroidHostAudioSettings(body);
                            respondNativeHost(requestId, true, 200, null,
                                    androidHostAudioSettings());
                        } catch (Throwable error) {
                            Log.e("RackForge", "Android audio settings failed", error);
                            respondNativeHost(requestId, false, 400,
                                    errorMessage(error), null);
                        }
                    });
                    return;
                } else if ("POST".equals(method)
                        && "/api/v1/host/audio/test".equals(path)) {
                    runOnUiThread(() -> {
                        if (!audioRunning) {
                            respondNativeHost(requestId, false, 409,
                                    "The Android audio engine is not ready.", null);
                            return;
                        }
                        playTestNote();
                        respondNativeHost(requestId, true, 200, null,
                                new JSONObject());
                    });
                    return;
                } else if ("GET".equals(method) && "/api/v1/config".equals(path)) {
                    result = new JSONObject()
                            .put("enabled", false)
                            .put("access", "local")
                            .put("port", 8787);
                } else if ("GET".equals(method) && "/api/v1/plugins".equals(path)) {
                    result = sharedPluginDescriptors();
                } else if ("GET".equals(method) && "/api/v1/controllers".equals(path)) {
                    // The shared Plugin Manager lists controllers through the
                    // same endpoint shape every platform serves.
                    result = new JSONObject(controllerCatalog(controllerStoreRoot()));
                } else if ("PUT".equals(method) && path.startsWith("/api/v1/controllers/")
                        && path.endsWith("/settings")) {
                    String controllerId = java.net.URLDecoder.decode(
                            path.substring("/api/v1/controllers/".length(),
                                    path.length() - "/settings".length()),
                            "UTF-8");
                    JSONObject body = new JSONObject(params.optString("body", "{}"));
                    JSONObject response = new JSONObject(controllerApplySettings(
                            controllerStoreRoot(), controllerId,
                            body.getJSONObject("values").toString()));
                    JSONArray repaint = response.optJSONArray("plan");
                    if (repaint != null) {
                        sendControllerPlanToKeyLab(repaint.toString(), midiGeneration);
                    }
                    result = new JSONObject().put("status", "ok");
                } else if ("PUT".equals(method) && path.startsWith("/api/v1/controllers/")
                        && path.endsWith("/output")) {
                    // The player allows -- or stops -- a package's messages
                    // to its controller.
                    String controllerId = java.net.URLDecoder.decode(
                            path.substring("/api/v1/controllers/".length(),
                                    path.length() - "/output".length()),
                            "UTF-8");
                    JSONObject body = new JSONObject(params.optString("body", "{}"));
                    result = new JSONObject(controllerAllowOutput(
                            controllerStoreRoot(), controllerId, body.getBoolean("allow")));
                    mainHandler.post(this::sendControllerConnectPlans);
                } else if ("POST".equals(method)
                        && "/api/v1/plugins/inspect".equals(path)) {
                    JSONObject body = new JSONObject(params.optString("body", "{}"));
                    result = inspectSelectedClientResource(body.getString("selection_id"));
                } else if ("POST".equals(method)
                        && "/api/v1/plugins/install".equals(path)) {
                    JSONObject body = new JSONObject(params.optString("body", "{}"));
                    result = installSelectedClientResource(body.getString("selection_id"));
                } else if ("POST".equals(method)
                        && "/api/v1/plugins/install/cancel".equals(path)) {
                    cancelPluginInstall();
                    result = new JSONObject().put("status", "cancellation_requested");
                } else if ("POST".equals(method)
                        && "/api/v1/resources/selections/release".equals(path)) {
                    JSONObject body = new JSONObject(params.optString("body", "{}"));
                    releaseSelectedClientResource(body.getString("selection_id"));
                    result = new JSONObject().put("status", "released");
                } else if ("POST".equals(method)
                        && "/api/v1/plugins/install-local".equals(path)) {
                    respondNativeHost(requestId, true, 202, null,
                            new JSONObject().put("status", "picker_opening"));
                    runOnUiThread(this::choosePluginFile);
                    return;
                } else if ("GET".equals(method) && "/api/v1/diagnostics".equals(path)) {
                    result = sharedDiagnostics();
                } else if ("POST".equals(method)
                        && "/api/v1/resources/grants".equals(path)) {
                    JSONObject body = requestBody(params);
                    requireCurrentPlugin(body.getString("plugin_id"));
                    result = pluginResourceBindings();
                } else if ("POST".equals(method)
                        && "/api/v1/resources/status".equals(path)) {
                    JSONObject body = requestBody(params);
                    requireCurrentPlugin(body.getString("plugin_id"));
                    result = pluginResourceStatus();
                } else if ("POST".equals(method)
                        && "/api/v1/resources/browse".equals(path)) {
                    JSONObject body = requestBody(params);
                    requireCurrentPlugin(body.getString("plugin_id"));
                    String parentId = body.isNull("parent_id")
                            ? null : body.optString("parent_id", null);
                    result = pluginResourceEntries(body.getString("grant_id"), parentId);
                } else if ("POST".equals(method)
                        && "/api/v1/resources/load".equals(path)) {
                    JSONObject body = requestBody(params);
                    requireCurrentPlugin(body.getString("plugin_id"));
                    String instanceId = body.optString("instance_id", "android-main");
                    if (!"android-main".equals(instanceId)) {
                        throw new IllegalArgumentException(
                                "Resource target belongs to another plugin instance");
                    }
                    result = loadGrantedPluginResource(body);
                } else if ("POST".equals(method)
                        && path.startsWith("/api/v1/plugins/")
                        && path.endsWith("/activate")) {
                    String pluginId = path.substring("/api/v1/plugins/".length(),
                            path.length() - "/activate".length());
                    JSONObject plugin = installedPluginRecord(pluginId);
                    if (plugin == null || !plugin.optBoolean("compatible")) {
                        respondNativeHost(requestId, false, 404,
                                "Plugin is not installed or compatible.", null);
                        return;
                    }
                    if (engineStarting) {
                        respondNativeHost(requestId, false, 409,
                                "RackForge is already changing plugins.", null);
                        return;
                    }
                    respondNativeHost(requestId, true, 202, null,
                            new JSONObject().put("status", "activating")
                                    .put("plugin_id", pluginId));
                    runOnUiThread(() -> activatePlugin(
                            plugin.optString("package_root"),
                            plugin.optString("plugin_name", pluginId),
                            plugin.optString("version")));
                    return;
                } else if ("POST".equals(method)
                        && path.startsWith("/api/v1/plugins/")
                        && path.endsWith("/deactivate")) {
                    String pluginId = java.net.URLDecoder.decode(
                            path.substring("/api/v1/plugins/".length(),
                                    path.length() - "/deactivate".length()),
                            "UTF-8");
                    if (installedPluginRecord(pluginId) == null) {
                        respondNativeHost(requestId, false, 404,
                                "Plugin is not installed.", null);
                        return;
                    }
                    if (engineStarting) {
                        respondNativeHost(requestId, false, 409,
                                "RackForge is already changing plugins.", null);
                        return;
                    }
                    respondNativeHost(requestId, true, 202, null,
                            new JSONObject().put("status", "deactivating")
                                    .put("plugin_id", pluginId));
                    runOnUiThread(() -> deactivatePlugin(pluginId));
                    return;
                } else if ("DELETE".equals(method)
                        && path.startsWith("/api/v1/plugins/")) {
                    String pluginId = path.substring("/api/v1/plugins/".length());
                    JSONObject body = requestBody(params);
                    result = uninstallPluginPackage(
                            pluginId,
                            body.optBoolean("delete_presets", false),
                            body.optBoolean("delete_plugin_data", false));
                } else if ("GET".equals(method) && path.startsWith("/api/v1/plugins/")) {
                    String pluginId = path.substring("/api/v1/plugins/".length());
                    JSONObject descriptor = sharedPluginDescriptor(pluginId);
                    if (descriptor == null) {
                        respondNativeHost(requestId, false, 404,
                                "Plugin is not installed.", null);
                        return;
                    }
                    result = descriptor;
                } else {
                    respondNativeHost(requestId, false, 404,
                            "Android host route is not available: " + path, null);
                    return;
                }
                respondNativeHost(requestId, true, 200, null, result);
            } catch (Throwable error) {
                Log.e("RackForge", "Android host request failed", error);
                respondNativeHost(requestId, false, 500,
                        error.getMessage() == null ? error.toString() : error.getMessage(), null);
            }
        }, "rackforge-native-host-http").start();
    }

    private static JSONObject requestBody(JSONObject params) throws Exception {
        String body = params.optString("body", "{}");
        return body == null || body.isBlank() ? new JSONObject() : new JSONObject(body);
    }

    private void requireCurrentPlugin(String pluginId) throws Exception {
        String currentPluginId = new JSONObject(pluginWebContext())
                .getJSONObject("instance").getString("plugin_id");
        if (!currentPluginId.equals(pluginId)) {
            throw new IllegalArgumentException(
                    "Resource request belongs to another plugin instance");
        }
    }

    /**
     * A plugin this host can use: an instrument for PLAY's stage, or an
     * effect for the chain after it. Anything else is listed as unavailable
     * and never reaches a runtime.
     */
    private static boolean usableOnAndroid(JSONObject plugin) {
        return plugin.optBoolean("compatible") || plugin.optBoolean("chainable");
    }

    private JSONArray sharedPluginDescriptors() throws Exception {
        JSONArray installed = new JSONObject(
                installedPlugins(pluginStoreRoot().getAbsolutePath()))
                .getJSONArray("plugins");
        JSONArray descriptors = new JSONArray();
        for (int index = 0; index < installed.length(); index++) {
            JSONObject plugin = installed.getJSONObject(index);
            if (!usableOnAndroid(plugin)) continue;
            descriptors.put(sharedPluginDescriptor(plugin));
        }
        return descriptors;
    }

    private JSONObject sharedPluginDescriptor(String pluginId) throws Exception {
        JSONObject plugin = installedPluginRecord(pluginId);
        return plugin != null ? sharedPluginDescriptor(plugin) : null;
    }

    private JSONObject installedPluginRecord(String pluginId) throws Exception {
        JSONArray installed = new JSONObject(
                installedPlugins(pluginStoreRoot().getAbsolutePath()))
                .getJSONArray("plugins");
        for (int index = 0; index < installed.length(); index++) {
            JSONObject plugin = installed.getJSONObject(index);
            if (pluginId.equals(plugin.optString("plugin_id"))
                    && usableOnAndroid(plugin)) {
                return plugin;
            }
        }
        return null;
    }

    /** Where each usable installed plugin lives, by id: a Rack Slot saved
     *  without a state has one made from its plugin's package. */
    private JSONObject installedPackageRoots() throws Exception {
        JSONArray installed = new JSONObject(
                installedPlugins(pluginStoreRoot().getAbsolutePath()))
                .getJSONArray("plugins");
        JSONObject roots = new JSONObject();
        for (int index = 0; index < installed.length(); index++) {
            JSONObject plugin = installed.getJSONObject(index);
            if (usableOnAndroid(plugin) && plugin.has("package_root")) {
                roots.put(plugin.getString("plugin_id"), plugin.getString("package_root"));
            }
        }
        return roots;
    }

    private JSONObject sharedPluginDescriptor(JSONObject plugin) throws Exception {
        String pluginId = plugin.getString("plugin_id");
        String assetVersion = "?v=" + Uri.encode(plugin.getString("version"));
        JSONArray surfaces = new JSONArray();
        String playEntry = plugin.optString("web_entry", "");
        if (!playEntry.isBlank()) {
            surfaces.put(new JSONObject()
                    .put("kind", "play")
                    .put("entry_url", "https://" + APP_HOST + "/plugin-assets/"
                            + Uri.encode(pluginId) + "/" + playEntry + assetVersion));
        }
        String configEntry = plugin.optString("config_web_entry", "");
        if (!configEntry.isBlank()) {
            surfaces.put(new JSONObject()
                    .put("kind", "config")
                    .put("entry_url", "https://" + APP_HOST + "/plugin-assets/"
                            + Uri.encode(pluginId) + "/" + configEntry + assetVersion));
        }
        JSONArray resources = plugin.optJSONArray("resources");
        JSONObject packageBranding = plugin.optJSONObject("branding");
        JSONObject branding = null;
        if (packageBranding != null) {
            String assetBase = "https://" + APP_HOST + "/plugin-assets/"
                    + Uri.encode(pluginId) + "/";
            branding = new JSONObject()
                    .put("icon_url", assetBase + Uri.encode(packageBranding.getString("icon"), "/") + assetVersion)
                    .put("banner_url", assetBase + Uri.encode(packageBranding.getString("banner"), "/") + assetVersion)
                    .put("splash_url", assetBase + Uri.encode(packageBranding.getString("splash"), "/") + assetVersion);
            if (packageBranding.has("background_color")) {
                branding.put("background_color", packageBranding.getString("background_color"));
            }
            if (packageBranding.has("accent_color")) {
                branding.put("accent_color", packageBranding.getString("accent_color"));
            }
        }
        return new JSONObject()
                .put("plugin_id", pluginId)
                .put("plugin_name", plugin.getString("plugin_name"))
                .put("version", plugin.getString("version"))
                .put("kind", plugin.getString("kind"))
                // `active` is the persisted package-enable flag. A runtime replacement is a
                // separate transient condition and must never make every plugin look disabled.
                .put("active", plugin.optBoolean("active"))
                .put("transitioning", engineStarting)
                .put("managed", true)
                .put("api_version", plugin.optInt("web_api_version", 0))
                .put("branding", branding == null ? JSONObject.NULL : branding)
                .put("surfaces", surfaces)
                .put("resources", resources == null ? new JSONArray() : resources)
                // An effect is built here on demand out of the store, so the
                // drawer may offer one this session has never loaded.
                .put("chainable", plugin.optBoolean("chainable"))
                .put("suggested_chain", plugin.optJSONArray("suggested_chain") == null
                        ? new JSONArray() : plugin.optJSONArray("suggested_chain"));
    }

    private JSONObject uninstallPluginPackage(String pluginId,
            boolean deletePresets, boolean deletePluginData) throws Exception {
        if (engineStarting) {
            throw new IllegalStateException("RackForge is already changing plugins.");
        }
        JSONObject target = installedPluginRecord(pluginId);
        if (target == null) {
            throw new IllegalArgumentException("Plugin is not installed or compatible.");
        }
        boolean wasActive = target.optBoolean("active") || !target.isNull("active_version");
        engineStarting = true;
        try {
            if (wasActive) {
                releaseAllVirtualMidi();
                releaseMidiNotes();
                audioRunning = false;
                stopNativeAudio();
                stopService(new Intent(this, AudioEngineService.class));
            }
            String payload = uninstallPluginPackage(
                    pluginId,
                    pluginStoreRoot().getAbsolutePath(),
                    pluginDataRoot().getAbsolutePath(),
                    deletePresets,
                    deletePluginData);
            if (payload == null || payload.isBlank()) {
                throw new IllegalStateException("The native runtime did not remove the plugin.");
            }
            JSONObject removed = new JSONObject(payload);
            if (deletePluginData && removed.optBoolean("plugin_data_deleted", false)) {
                clearPluginDataPreferences(pluginId);
            }
            if (wasActive) {
                preferences.edit().remove("plugin.active_root").apply();
                List<String> candidates = startupPluginRoots(pluginStoreRoot());
                boolean activated = false;
                Throwable activationError = null;
                for (String root : candidates) {
                    try {
                        if (!activateInstalledPlugin(root, pluginStoreRoot().getAbsolutePath(),
                                pluginDataRoot().getAbsolutePath())) {
                            throw new IllegalStateException("The fallback plugin was rejected.");
                        }
                        activated = true;
                        break;
                    } catch (Throwable error) {
                        activationError = error;
                        Log.w("RackForge", "Fallback plugin is unavailable: " + root, error);
                    }
                }
                if (activated) {
                    refreshActivePluginMetadata();
                    restoreActivePluginResources();
                    restorePersistedPluginSound();
                    restorePersistedPlayChain();
                    preferences.edit().putString(
                            "plugin.active_root", pluginPackageRoot.getAbsolutePath()).apply();
                    startAudio();
                    currentPage = "play";
                    pluginWebSurface = "play";
                } else {
                    activePluginName = "No plugin";
                    activePluginVersion = "";
                    pluginPackageRoot = null;
                    pluginWebEntry = null;
                    pluginConfigWebEntry = null;
                    currentPage = "idle";
                    if (activationError != null) {
                        removed.put("fallback_warning",
                                activationError.getMessage() == null
                                        ? activationError.toString()
                                        : activationError.getMessage());
                    }
                }
            }
            if (!keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath())) {
                removed.put("controller_warning", "Controller plugin catalog could not be synchronized.");
            }
            runOnUiThread(() -> {
                if (activePluginLabel != null) activePluginLabel.setText(activePluginDisplayName());
                if (wasActive && pluginPackageRoot == null) showIdle();
                else if (wasActive) showPlay();
                else emitSessionSnapshot();
            });
            return removed;
        } catch (Throwable error) {
            if (wasActive) {
                try {
                    if (installedPluginRecord(pluginId) != null && !audioRunning) startAudio();
                } catch (Throwable recoveryError) {
                    error.addSuppressed(recoveryError);
                    Log.e("RackForge", "Could not restore audio after uninstall failure", recoveryError);
                }
            }
            if (error instanceof Exception) throw (Exception) error;
            throw new IllegalStateException(error);
        } finally {
            finishPluginTransition();
        }
    }

    private void clearPluginDataPreferences(String pluginId) {
        String[] prefixes = {
                "resource.binding." + pluginId + ".",
                "resource.active_grant." + pluginId + ".",
                "resource.active_entry." + pluginId + "."
        };
        Set<String> grantIds = new HashSet<>();
        SharedPreferences.Editor editor = preferences.edit();
        for (Map.Entry<String, ?> entry : preferences.getAll().entrySet()) {
            boolean owned = false;
            for (String prefix : prefixes) {
                if (entry.getKey().startsWith(prefix)) {
                    owned = true;
                    break;
                }
            }
            if (!owned) continue;
            if (entry.getValue() instanceof String) {
                String grantId = (String) entry.getValue();
                if (!grantId.isBlank() && !"__grant_root__".equals(grantId)) {
                    grantIds.add(grantId);
                }
            }
            editor.remove(entry.getKey());
        }
        editor.remove("plugin.selected_sound." + pluginId);
        for (String grantId : grantIds) {
            editor.remove("resource.uri." + grantId);
            editor.remove("resource.name." + grantId);
            editor.remove("resource.kind." + grantId);
        }
        editor.apply();
    }

    /**
     * Publishes Android audio and MIDI through the same host contract consumed by the
     * Desktop, Raspberry Pi and remote Web settings screen. The shared UI owns the
     * presentation; Android only describes and applies capabilities of its native host.
     */
    private JSONObject androidHostAudioSettings() throws Exception {
        refreshAudioOutputs();
        JSONArray outputs = new JSONArray();
        for (AudioOutputChoice choice : audioOutputChoices) {
            outputs.put(new JSONObject()
                    .put("driver", "AAudio")
                    .put("name", choice.label)
                    .put("is_default", choice.id == 0)
                    .put("channels", 2)
                    .put("default_sample_rate", SAMPLE_RATE)
                    .put("sample_rates", new JSONArray().put(SAMPLE_RATE))
                    .put("buffer_frames", new JSONArray()
                            .put(128).put(256).put(512)));
        }

        JSONArray midiInputs = new JSONArray();
        Set<String> connectedMidiInputs = connectedAndroidMidiInputNames();
        for (String input : connectedMidiInputs) midiInputs.put(input);

        Set<String> enabledMidiInputs = preferences.getStringSet("midi.inputs", null);
        if (enabledMidiInputs == null) enabledMidiInputs = connectedMidiInputs;
        JSONArray enabledMidi = new JSONArray();
        new java.util.TreeSet<>(enabledMidiInputs).forEach(enabledMidi::put);

        JSONObject runtime;
        try {
            runtime = new JSONObject(nativeAudioStatus());
        } catch (Throwable error) {
            runtime = new JSONObject().put("status", audioRunning ? "running" : "starting");
        }

        return new JSONObject()
                .put("status", "ok")
                .put("host", "Android AAudio")
                .put("inventory", new JSONObject()
                        .put("drivers", new JSONArray().put(new JSONObject()
                                .put("name", "AAudio")
                                .put("available", true)
                                .put("detail", "Android native low-latency callback")))
                        .put("outputs", outputs)
                        // Audio capture is intentionally not advertised until the Android
                        // engine can route it into effect plugins without leaving the RT path.
                        .put("inputs", new JSONArray())
                        .put("midi_inputs", midiInputs))
                .put("preferences", new JSONObject()
                        .put("schema_version", 1)
                        .put("driver", "AAudio")
                        .put("output_device", selectedAudioOutputLabel())
                        .put("sample_rate_hz", SAMPLE_RATE)
                        .put("buffer_frames", 128 << Math.max(0, Math.min(2, latencyMode)))
                        .put("output_gain_db", outputGainDb)
                        .put("midi_inputs", enabledMidi))
                .put("runtime", runtime)
                .put("runtime_status", runtime.toString(2));
    }

    private void applyAndroidHostAudioSettings(JSONObject draft) throws Exception {
        if (draft.optInt("schema_version", 1) != 1) {
            throw new IllegalArgumentException("Unsupported audio settings schema.");
        }
        if (!"AAudio".equals(draft.optString("driver"))) {
            throw new IllegalArgumentException("Android supports the AAudio driver only.");
        }
        if (draft.optInt("sample_rate_hz", SAMPLE_RATE) != SAMPLE_RATE) {
            throw new IllegalArgumentException(
                    "This Android runtime currently operates at " + SAMPLE_RATE + " Hz.");
        }

        refreshAudioOutputs();
        String outputName = draft.getString("output_device");
        AudioOutputChoice selectedOutput = null;
        for (AudioOutputChoice choice : audioOutputChoices) {
            if (choice.label.equals(outputName)) {
                selectedOutput = choice;
                break;
            }
        }
        if (selectedOutput == null) {
            throw new IllegalArgumentException("The selected audio output is disconnected.");
        }

        int requestedBuffer = draft.optInt("buffer_frames", 256);
        int nextLatencyMode = switch (requestedBuffer) {
            case 128 -> 0;
            case 256 -> 1;
            case 512 -> 2;
            default -> throw new IllegalArgumentException(
                    "Android buffer must be 128, 256 or 512 frames.");
        };
        int nextGain = draft.optInt("output_gain_db", 0);
        if (nextGain < 0 || nextGain > 12 || nextGain % 3 != 0) {
            throw new IllegalArgumentException(
                    "Android output gain must be 0, 3, 6, 9 or 12 dB.");
        }

        Set<String> connectedMidiInputs = connectedAndroidMidiInputNames();
        Set<String> nextMidiInputs = new java.util.HashSet<>();
        JSONArray requestedMidi = draft.optJSONArray("midi_inputs");
        if (requestedMidi != null) {
            for (int index = 0; index < requestedMidi.length(); index++) {
                String input = requestedMidi.getString(index);
                if (connectedMidiInputs.contains(input)) nextMidiInputs.add(input);
            }
        }
        // A temporarily disconnected approved device remains approved and will reconnect
        // by its persisted identity instead of disappearing from the global MIDI filter.
        Set<String> previousMidiInputs = preferences.getStringSet("midi.inputs", null);
        if (previousMidiInputs != null) {
            for (String input : previousMidiInputs) {
                if (!connectedMidiInputs.contains(input)) nextMidiInputs.add(input);
            }
        }

        boolean restartAudio = selectedAudioDeviceId != selectedOutput.id
                || latencyMode != nextLatencyMode;
        boolean reopenMidi = previousMidiInputs == null
                || !previousMidiInputs.equals(nextMidiInputs);
        selectedAudioDeviceId = selectedOutput.id;
        selectedAudioDeviceKey = selectedOutput.key;
        latencyMode = nextLatencyMode;
        outputGainDb = nextGain;
        preferences.edit()
                .putString("audio.output", selectedAudioDeviceKey)
                .putInt("audio.latency", latencyMode)
                .putInt("audio.gain_db", outputGainDb)
                .putStringSet("midi.inputs", new java.util.HashSet<>(nextMidiInputs))
                .apply();
        setNativeOutputGain(outputGainDb);
        if (restartAudio && audioRunning) switchAudioOutput();
        if (reopenMidi && audioRunning) {
            closeMidi();
            openMidiInputs();
        }
    }

    private Set<String> connectedAndroidMidiInputNames() {
        Set<String> inputs = new java.util.TreeSet<>();
        MidiManager midiManager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (midiManager == null) return inputs;
        for (MidiDeviceInfo info : midiManager.getDevices()) {
            if (!isPlayableMidiDevice(info)) continue;
            boolean hasOutput = false;
            for (MidiDeviceInfo.PortInfo port : info.getPorts()) {
                if (port.getType() == MidiDeviceInfo.PortInfo.TYPE_OUTPUT) {
                    hasOutput = true;
                    break;
                }
            }
            if (hasOutput) inputs.add(midiDeviceName(info));
        }
        return inputs;
    }

    private JSONObject sharedDiagnostics() throws Exception {
        JSONObject audioStatus;
        try {
            audioStatus = new JSONObject(nativeAudioStatus());
        } catch (Throwable error) {
            audioStatus = new JSONObject();
        }
        AudioManager audioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        JSONArray audioOutputs = new JSONArray();
        for (AudioDeviceInfo output : audioManager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            if (!output.isSink()) continue;
            String name = output.getProductName() == null
                    ? "Audio device" : output.getProductName().toString();
            audioOutputs.put(new JSONObject()
                    .put("id", output.getId())
                    .put("name", name)
                    .put("detail", typeLabel(output.getType()) + " · "
                            + channelSummary(output.getChannelCounts())));
        }
        JSONArray midiDevices = new JSONArray();
        MidiManager midiManager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (midiManager != null) {
            for (MidiDeviceInfo device : midiManager.getDevices()) {
                midiDevices.put(new JSONObject()
                        .put("name", midiDeviceName(device))
                        .put("detail", device.getPorts().length + " ports · type "
                                + device.getType()));
            }
        }
        JSONArray usbDevices = new JSONArray();
        UsbManager usbManager = (UsbManager) getSystemService(Context.USB_SERVICE);
        for (UsbDevice device : usbManager.getDeviceList().values()) {
            String name = device.getProductName();
            if (name == null || name.isBlank()) name = device.getDeviceName();
            usbDevices.put(new JSONObject()
                    .put("name", name)
                    .put("detail", String.format(Locale.ROOT,
                            "VID %04X · PID %04X · %d interfaces",
                            device.getVendorId(), device.getProductId(),
                            device.getInterfaceCount())));
        }
        return new JSONObject()
                .put("platform", "Android native")
                .put("version", BuildConfig.VERSION_NAME)
                .put("revision", BuildConfig.RACKFORGE_REVISION)
                .put("audio_running", audioRunning)
                .put("selected_audio_output", selectedAudioOutputLabel())
                .put("selected_audio_device_id", selectedAudioDeviceId)
                .put("audio_status", audioStatus)
                .put("audio_outputs", audioOutputs)
                .put("midi_devices", midiDevices)
                .put("usb_devices", usbDevices);
    }

    private void respondNativeHost(String requestId, boolean ok, int status,
            String error, Object result) {
        try {
            JSONObject response = new JSONObject()
                    .put("protocol", HOST_PROTOCOL)
                    .put("kind", "response")
                    .put("request_id", requestId)
                    .put("ok", ok)
                    .put("status", status);
            if (error != null) response.put("error", error);
            if (result != null) response.put("result", result);
            postNativeHostMessage(response);
        } catch (Exception responseError) {
            Log.e("RackForge", "Could not encode native host response", responseError);
        }
    }

    private void emitNativeSessionEvent(String event, String payload) {
        try {
            JSONObject message = new JSONObject()
                    .put("protocol", HOST_PROTOCOL)
                    .put("kind", "event")
                    .put("channel", "session")
                    .put("event", event);
            if (payload != null) message.put("payload", payload);
            postNativeHostMessage(message);
        } catch (Exception error) {
            Log.e("RackForge", "Could not encode native session event", error);
        }
    }

    private void postNativeHostMessage(JSONObject message) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post(() -> postNativeHostMessage(message));
            return;
        }
        if (!sharedUiReady) return;
        webView.evaluateJavascript(
                "window.postMessage(" + message + ",window.location.origin);", null);
    }

    private void emitSessionSnapshot() {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post(this::emitSessionSnapshot);
            return;
        }
        if (!nativeSessionConnected || !sharedUiReady) return;
        try {
            JSONObject snapshot = sharedSessionSnapshot();
            emitNativeSessionEvent("message", new JSONObject()
                    .put("status", "snapshot")
                    .put("snapshot", snapshot)
                    .toString());
        } catch (Throwable error) {
            Log.e("RackForge", "Could not publish Android session snapshot", error);
        }
    }

    /** What LIVE has loaded, as the native library records it. */
    private JSONObject sharedLiveState() throws Exception {
        try {
            return new JSONObject(liveCommand(pluginDataRoot().getAbsolutePath(),
                    new JSONObject().put("kind", "state").toString()));
        } catch (Throwable error) {
            Log.w("RackForge", "LIVE state unavailable", error);
            return new JSONObject().put("mode", "rack");
        }
    }

    private JSONObject sharedSessionSnapshot() throws Exception {
        nativeSessionRevision++;
        JSONArray instances = new JSONArray();
        JSONObject context = null;
        try {
            String contextJson = pluginWebContext();
            if (contextJson != null && !contextJson.isBlank()) {
                context = new JSONObject(contextJson);
                instances.put(context.getJSONObject("instance"));
            }
        } catch (Throwable ignored) {
            // Engine start and plugin replacement intentionally publish an empty session.
        }
        String mode = "idle".equals(currentPage) ? "idle"
                : "live".equals(currentPage) ? "live" : "play";
        JSONObject snapshot = new JSONObject()
                .put("schema_version", 14)
                .put("session_id", "android.main")
                .put("revision", nativeSessionRevision)
                .put("active_mode", mode)
                .put("master_level", nativeMasterLevel())
                .put("master_pan", nativeMasterPan())
                .put("live", sharedLiveState())
                .put("parameter_links", parameterLinks());
        // The chain is the player's; the instances are the effects the engine
        // could build out of it, and each is what a panel opens on.
        //
        // A chain is published as soon as this instrument has one recorded,
        // even when it is empty: an empty chain is the player's answer and an
        // absent one means they have never been asked, which is what lets the
        // interface adopt the chain the instrument suggests exactly once.
        String activePlugin = context == null ? ""
                : context.getJSONObject("instance").optString("plugin_id", "");
        if (!activePlugin.isBlank() && preferences.contains(playChainKey(activePlugin))) {
            snapshot.put("play_chains", new JSONArray().put(new JSONObject()
                    .put("instrument_id", ANDROID_INSTANCE_ID)
                    .put("effects", persistedPlayChain(activePlugin))));
            JSONArray voices = playChainInstances();
            for (int index = 0; index < voices.length(); index++) {
                instances.put(voices.getJSONObject(index));
            }
        }
        snapshot.put("instances", instances);
        if (instances.length() > 0) snapshot.put("active_instance_id", ANDROID_INSTANCE_ID);
        if (context != null && !context.isNull("program_draft")) {
            snapshot.put("program_draft", context.get("program_draft"));
        }
        if (context != null && !context.isNull("audition")) {
            snapshot.put("audition", context.get("audition"));
        }
        return snapshot;
    }

    private void handleSharedSessionPayload(String payload) {
        try {
            JSONObject request = new JSONObject(payload);
            String operation = request.optString("op");
            if ("snapshot".equals(operation)) {
                emitSessionSnapshot();
                return;
            }
            if ("output_meter".equals(operation)) {
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "output_meter")
                        .put("meter", new JSONObject(outputMeterSnapshot()))
                        .toString());
                return;
            }
            if ("virtual_midi".equals(operation)) {
                acceptVirtualMidi(request);
                return;
            }
            if ("release_virtual_midi".equals(operation)) {
                releaseVirtualMidi(request.getString("client_id"));
                return;
            }
            // LIVE's library -- Racks, Songs, Setlists -- kept by the native
            // engine in the data root, as the Pi and the desktop keep it. An
            // edit is answered once it is stored; left unanswered, Save waited
            // for ever.
            if ("performance_snapshot".equals(operation)) {
                emitNativeSessionEvent("message", performanceCommand(
                        pluginDataRoot().getAbsolutePath(), request.toString(), "{}"));
                return;
            }
            if ("edit_performance".equals(operation)) {
                pluginParameterExecutor.execute(() -> {
                    try {
                        emitNativeSessionEvent("message", performanceCommand(
                                pluginDataRoot().getAbsolutePath(), request.toString(),
                                installedPackageRoots().toString()));
                    } catch (Throwable error) {
                        Log.e("RackForge", "Saving to the LIVE library failed", error);
                        emitSharedSessionError(error);
                    }
                });
                return;
            }
            if ("plugin_presets".equals(operation)) {
                JSONArray presets = new JSONArray(pluginStateCommand("list_presets", "{}"));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_presets")
                        .put("plugin_id", request.getString("plugin_id"))
                        .put("presets", presets)
                        .toString());
                return;
            }
            if ("plugin_preset".equals(operation)) {
                JSONObject preset = new JSONObject(pluginStateCommand("preset", new JSONObject()
                        .put("preset_id", request.getString("preset_id"))
                        .toString()));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset")
                        .put("preset", preset)
                        .toString());
                return;
            }
            if ("save_plugin_preset".equals(operation)) {
                JSONObject preset = new JSONObject(pluginStateCommand("save_preset", new JSONObject()
                        .put("name", request.getString("name"))
                        .toString()));
                JSONArray presets = new JSONArray(pluginStateCommand("list_presets", "{}"));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_saved")
                        .put("preset", preset)
                        .put("presets", presets)
                        .toString());
                return;
            }
            if ("load_plugin_preset".equals(operation)) {
                JSONObject preset = new JSONObject(pluginStateCommand("load_preset", new JSONObject()
                        .put("preset_id", request.getString("preset_id"))
                        .toString()));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_loaded")
                        .put("preset", preset)
                        .put("revision", 0)
                        .toString());
                emitSessionSnapshot();
                return;
            }
            if ("rename_plugin_preset".equals(operation)) {
                JSONObject preset = new JSONObject(pluginStateCommand("rename_preset", new JSONObject()
                        .put("preset_id", request.getString("preset_id"))
                        .put("name", request.getString("name"))
                        .toString()));
                JSONArray presets = new JSONArray(pluginStateCommand("list_presets", "{}"));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_renamed")
                        .put("preset", preset)
                        .put("presets", presets)
                        .toString());
                return;
            }
            if ("delete_plugin_preset".equals(operation)) {
                String presetId = request.getString("preset_id");
                pluginStateCommand("delete_preset", new JSONObject()
                        .put("preset_id", presetId)
                        .toString());
                JSONArray presets = new JSONArray(pluginStateCommand("list_presets", "{}"));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_deleted")
                        .put("plugin_id", request.getString("plugin_id"))
                        .put("preset_id", presetId)
                        .put("presets", presets)
                        .toString());
                return;
            }
            if ("export_plugin_preset".equals(operation)) {
                JSONObject exported = new JSONObject(pluginStateCommand("export_preset", new JSONObject()
                        .put("preset_id", request.getString("preset_id"))
                        .toString()));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_exported")
                        .put("file_name", exported.getString("file_name"))
                        .put("file", exported.getJSONObject("file"))
                        .toString());
                return;
            }
            if ("inspect_plugin_preset".equals(operation)) {
                JSONObject preview = new JSONObject(pluginStateCommand("inspect_preset", new JSONObject()
                        .put("file", request.getJSONObject("file"))
                        .toString()));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_inspected")
                        .put("preview", preview)
                        .toString());
                return;
            }
            if ("import_plugin_preset".equals(operation)) {
                JSONObject preset = new JSONObject(pluginStateCommand("import_preset", new JSONObject()
                        .put("file", request.getJSONObject("file"))
                        .put("conflict_policy", request.optString("conflict_policy", "reject"))
                        .toString()));
                JSONArray presets = new JSONArray(pluginStateCommand("list_presets", "{}"));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_preset_imported")
                        .put("preset", preset)
                        .put("presets", presets)
                        .toString());
                return;
            }
            if ("materialize_plugin_state".equals(operation)) {
                handleMaterializePluginStateSessionRequest(request);
                return;
            }
            if ("plugin_catalog".equals(operation)) {
                handlePluginCatalogSessionRequest(request);
                return;
            }
            if ("plugin_parameters".equals(operation)
                    || "set_plugin_parameter".equals(operation)
                    || "plugin_state_parameters".equals(operation)
                    || "set_plugin_state_parameter".equals(operation)) {
                handlePluginParameterSessionRequest(operation, request);
                return;
            }
            if ("midi_sources".equals(operation)) {
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "midi_sources")
                        .put("sources", midiSourceStatuses())
                        .toString());
                return;
            }
            // Android captures no audio. It says so, as the browser and the
            // desktop do: left unanswered, the request held the UI's request
            // queue for its whole 30-second timeout, and a plugin opened
            // meanwhile waited that long for its parameters.
            if ("audio_input".equals(operation)) {
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "audio_input")
                        .put("input", new JSONObject()
                                .put("availability", "unsupported")
                                .put("device_channels", 0)
                                .put("captured", new JSONArray())
                                .put("gain_db", 0)
                                .put("cable_routing", false)
                                .put("peaks", new JSONArray())
                                .put("reason", "RackForge for Android does not capture audio"))
                        .toString());
                return;
            }
            if ("begin_midi_learn".equals(operation)) {
                validateMidiLearnTarget(
                        request.getString("instance_id"),
                        request.getInt("parameter_index"));
                long learnId;
                synchronized (midiLearnLock) {
                    learnId = nextMidiLearnId++;
                    midiLearn = new MidiLearnState(learnId);
                }
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "midi_learn_started")
                        .put("learn_id", learnId)
                        .toString());
                return;
            }
            if ("midi_learn_status".equals(operation)) {
                long learnId = request.getLong("learn_id");
                JSONObject candidate;
                synchronized (midiLearnLock) {
                    if (midiLearn == null || midiLearn.id != learnId) {
                        throw new IllegalArgumentException("Unknown MIDI Learn session " + learnId);
                    }
                    candidate = midiLearn.candidate;
                }
                JSONObject response = new JSONObject()
                        .put("status", "midi_learn_status")
                        .put("learn_id", learnId);
                if (candidate != null) response.put("candidate", candidate);
                emitNativeSessionEvent("message", response.toString());
                return;
            }
            if ("cancel_midi_learn".equals(operation)) {
                long learnId = request.getLong("learn_id");
                synchronized (midiLearnLock) {
                    if (midiLearn == null || midiLearn.id != learnId) {
                        throw new IllegalArgumentException("Unknown MIDI Learn session " + learnId);
                    }
                    midiLearn = null;
                }
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "midi_learn_cancelled")
                        .put("learn_id", learnId)
                        .toString());
                return;
            }
            // The player's controller maps, the inputs that came in, and the
            // controllers they make: kept and answered by the native engine,
            // as the desktop and the Pi do.
            if ("controller_maps".equals(operation)
                    || "midi_activity".equals(operation)
                    || "save_controller_map".equals(operation)
                    || "set_controller_takeover".equals(operation)
                    || "parameter_touch".equals(operation)
                    || "export_controller_map".equals(operation)
                    || "import_controller_map".equals(operation)
                    || "save_user_controller".equals(operation)) {
                emitNativeSessionEvent("message",
                        controllerSessionCommand(pluginDataRoot().getAbsolutePath(),
                                request.toString()));
                return;
            }
            if (!"dispatch".equals(operation)) {
                // Unanswered on purpose for now (LIVE, the sequencer, audio
                // health), but never silently: a request the UI waits on and
                // this host drops shows here first.
                Log.w("RackForge", "Shared UI session operation not handled on Android: " + operation);
                return;
            }
            JSONObject envelope = request.getJSONObject("envelope");
            JSONObject command = envelope.getJSONObject("command");
            String type = command.optString("type");
            switch (type) {
                case "set_master_level" -> runOnUiThread(() -> runConfirmedSharedCommand(
                        envelope, () -> setSharedMasterLevel(command.getInt("level"))));
                case "set_master_pan" -> runOnUiThread(() -> runConfirmedSharedCommand(
                        envelope, () -> setSharedMasterPan(command.getInt("pan"))));
                case "set_active_mode" -> runOnUiThread(() -> runConfirmedSharedCommand(
                        envelope, () -> setSharedActiveMode(command.getString("mode"))));
                case "select_plugin" -> runOnUiThread(() -> runConfirmedSharedCommand(
                        envelope, () -> selectSharedPlugin(command.getString("instance_id"))));
                case "select_sound" -> {
                    String target = command.optString("instance_id", "");
                    if (target.contains(CHAIN_INSTANCE_MARK)) {
                        selectChainProgram(envelope, target, command.optString("sound_id"));
                    } else {
                        selectControllerSound(command.optString("sound_id"), envelope);
                    }
                }
                case "set_play_chain" -> applySharedPlayChain(envelope, command);
                case "upsert_parameter_link" -> {
                    upsertParameterLink(command.getJSONObject("link"));
                    confirmSharedCommand(envelope);
                }
                case "remove_parameter_link" -> {
                    removeParameterLink(command.getString("link_id"));
                    confirmSharedCommand(envelope);
                }
                case "activate_live_target" ->
                        activateLiveTarget(envelope, command.getJSONObject("location"));
                case "set_live_browse_mode" -> runConfirmedSharedCommand(envelope, () ->
                        liveCommand(pluginDataRoot().getAbsolutePath(), new JSONObject()
                                .put("kind", "browse")
                                .put("mode", command.getString("mode"))
                                .toString()));
                // Answered, never dropped: a command the surface waits on and
                // this host cannot perform is refused out loud.
                case "preview_rack" -> previewRack(envelope, command.getJSONObject("rack"));
                default -> throw new UnsupportedOperationException(
                        "RackForge for Android cannot " + type.replace('_', ' ') + " yet");
            }
        } catch (Throwable error) {
            Log.e("RackForge", "Could not handle shared UI session request", error);
            try {
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "gateway_error")
                        .put("message", error.getMessage() == null
                                ? error.toString() : error.getMessage())
                        .toString());
            } catch (Exception ignored) {
                // Logging above is the final fallback when even JSON encoding fails.
            }
        }
    }

    /** The plugin PLAY is on, or null before one is playing. */
    private String activePluginId() {
        try {
            return new JSONObject(pluginWebContext())
                    .getJSONObject("instance").getString("plugin_id");
        } catch (Throwable error) {
            return null;
        }
    }

    /**
     * Where the chain after an instrument is kept.
     *
     * It belongs to the instrument, not to the session: each instrument comes
     * back with the effects that were left after it.
     */
    private static String playChainKey(String pluginId) {
        return "session.play_chain." + pluginId;
    }

    private JSONArray persistedPlayChain(String pluginId) {
        if (pluginId == null || pluginId.isBlank()) return new JSONArray();
        try {
            return new JSONArray(preferences.getString(playChainKey(pluginId), "[]"));
        } catch (Throwable error) {
            Log.e("RackForge", "Discarding a malformed persisted PLAY chain", error);
            preferences.edit().remove(playChainKey(pluginId)).apply();
            return new JSONArray();
        }
    }

    /** Builds again the chain this instrument was left playing through. */
    private void restorePersistedPlayChain() {
        String pluginId = activePluginId();
        JSONArray effects = persistedPlayChain(pluginId);
        if (effects.length() == 0) return;
        try {
            setPlayChain(effects.toString(), pluginStoreRoot().getAbsolutePath());
        } catch (Throwable error) {
            // An effect that will not build is skipped by the engine and the
            // rest of the chain still plays; only a refused chain lands here.
            Log.w("RackForge", "Could not restore the PLAY effects chain", error);
        }
    }

    /** The effects the engine actually built, as session instances. */
    private JSONArray playChainInstances() {
        try {
            return new JSONObject(playChain()).getJSONArray("instances");
        } catch (Throwable error) {
            return new JSONArray();
        }
    }

    /**
     * Replaces the chain after the instrument.
     *
     * What is remembered is what the player asked for, not what could be
     * built: an effect whose plugin is missing today stays in the chain and
     * plays again when it is installed.
     */
    private void applySharedPlayChain(JSONObject envelope, JSONObject command) {
        pluginParameterExecutor.execute(() -> {
            try {
                String instrument = command.optString("instrument_id", ANDROID_INSTANCE_ID);
                if (!ANDROID_INSTANCE_ID.equals(instrument)) {
                    throw new IllegalArgumentException(
                            "Android plays one instrument, not " + instrument);
                }
                JSONArray effects = command.optJSONArray("effects");
                if (effects == null) effects = new JSONArray();
                setPlayChain(effects.toString(), pluginStoreRoot().getAbsolutePath());
                String pluginId = activePluginId();
                if (pluginId != null) {
                    preferences.edit()
                            .putString(playChainKey(pluginId), effects.toString())
                            .apply();
                }
                runOnUiThread(() -> runConfirmedSharedCommand(envelope, () -> { }));
            } catch (Throwable error) {
                Log.e("RackForge", "Could not apply the PLAY effects chain", error);
                emitSharedSessionError(error);
            }
        });
    }

    /**
     * One effect of the chain takes its program. The chain remembers which:
     * the same effect twice is two settings.
     *
     * The command is confirmed once the program is in, like every other
     * shared command. It used not to be: the program loaded and the session
     * moved on, but the panel that asked waited out its timeout and told the
     * plugin the change had failed.
     */
    private void selectChainProgram(JSONObject envelope, String instanceId, String soundId) {
        if (soundId == null || soundId.isBlank()) {
            emitSharedSessionError(new IllegalArgumentException("No program was named."));
            return;
        }
        pluginParameterExecutor.execute(() -> {
            try {
                if (!selectChainSound(instanceId, soundId)) {
                    throw new IllegalStateException("The effect rejected program " + soundId);
                }
                rememberChainProgram(instanceId, soundId);
                runOnUiThread(() -> runConfirmedSharedCommand(envelope, () -> { }));
            } catch (Throwable error) {
                Log.e("RackForge", "Could not select the effect program " + soundId, error);
                emitSharedSessionError(error);
            }
        });
    }

    private void rememberChainProgram(String instanceId, String soundId) throws Exception {
        String pluginId = activePluginId();
        if (pluginId == null) return;
        int mark = instanceId.lastIndexOf(CHAIN_INSTANCE_MARK);
        if (mark < 0) return;
        String effectId = instanceId.substring(mark + CHAIN_INSTANCE_MARK.length());
        JSONArray effects = persistedPlayChain(pluginId);
        for (int index = 0; index < effects.length(); index++) {
            JSONObject effect = effects.getJSONObject(index);
            if (effectId.equals(effect.optString("id"))) effect.put("program_id", soundId);
        }
        preferences.edit().putString(playChainKey(pluginId), effects.toString()).apply();
    }

    /**
     * LITTLE edits the same chain the drawer does: the change is remembered
     * for this instrument, built by the engine, and published back to both
     * surfaces.
     */
    private void editControllerPlayChain(String type, JSONObject command) {
        pluginParameterExecutor.execute(() -> {
            try {
                String pluginId = activePluginId();
                if (pluginId == null) return;
                JSONArray effects = persistedPlayChain(pluginId);
                switch (type) {
                    case "play_chain_add" -> {
                        if (effects.length() >= MAX_PLAY_CHAIN_EFFECTS) return;
                        effects.put(new JSONObject()
                                .put("id", nextChainEffectId(effects))
                                .put("plugin_id", command.getString("plugin_id"))
                                .put("enabled", true));
                    }
                    case "play_chain_enabled" -> {
                        String effectId = command.getString("effect_id");
                        for (int index = 0; index < effects.length(); index++) {
                            JSONObject effect = effects.getJSONObject(index);
                            if (effectId.equals(effect.optString("id"))) {
                                effect.put("enabled", command.optBoolean("enabled", true));
                            }
                        }
                    }
                    case "play_chain_remove" -> {
                        String effectId = command.getString("effect_id");
                        JSONArray kept = new JSONArray();
                        for (int index = 0; index < effects.length(); index++) {
                            JSONObject effect = effects.getJSONObject(index);
                            if (!effectId.equals(effect.optString("id"))) kept.put(effect);
                        }
                        effects = kept;
                    }
                    default -> {
                        return;
                    }
                }
                setPlayChain(effects.toString(), pluginStoreRoot().getAbsolutePath());
                preferences.edit().putString(playChainKey(pluginId), effects.toString()).apply();
                keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
                runOnUiThread(() -> {
                    refreshKeyLabDisplay();
                    emitSessionSnapshot();
                });
            } catch (Throwable error) {
                Log.e("RackForge", "Could not edit the PLAY chain from LITTLE", error);
            }
        });
    }

    /** An id no effect of this chain holds, as the drawer names them. */
    private static String nextChainEffectId(JSONArray effects) {
        for (int candidate = 1; candidate <= MAX_PLAY_CHAIN_EFFECTS + 1; candidate++) {
            String id = "fx-" + candidate;
            boolean taken = false;
            for (int index = 0; index < effects.length(); index++) {
                JSONObject effect = effects.optJSONObject(index);
                if (effect != null && id.equals(effect.optString("id"))) {
                    taken = true;
                    break;
                }
            }
            if (!taken) return id;
        }
        return "fx-" + (effects.length() + 1);
    }

    private JSONArray parameterLinks() {
        try {
            return new JSONArray(preferences.getString("session.parameter_links", "[]"));
        } catch (Throwable error) {
            Log.e("RackForge", "Discarding malformed persisted MIDI parameter links", error);
            preferences.edit().remove("session.parameter_links").apply();
            return new JSONArray();
        }
    }

    private void validateMidiLearnTarget(String instanceId, int parameterIndex) throws Exception {
        if (!"android-main".equals(instanceId)) {
            throw new IllegalArgumentException(
                    "Android MIDI Learn cannot audition inactive Rack Slot " + instanceId);
        }
        JSONObject response = new JSONObject(pluginParameterCommand(
                "plugin_parameters",
                new JSONObject().put("instance_id", instanceId).toString()));
        JSONArray parameters = response.getJSONObject("schema").getJSONArray("parameters");
        for (int index = 0; index < parameters.length(); index++) {
            JSONObject parameter = parameters.getJSONObject(index);
            if (parameter.optInt("index", -1) != parameterIndex) continue;
            JSONObject flags = parameter.optJSONObject("flags");
            JSONObject kind = parameter.optJSONObject("kind");
            if ((flags != null && flags.optBoolean("read_only"))
                    || (kind != null && "meter".equals(kind.optString("type")))) {
                throw new IllegalArgumentException(
                        parameter.optString("name", "Parameter") + " is read-only");
            }
            return;
        }
        throw new IllegalArgumentException("Unknown plugin parameter " + parameterIndex);
    }

    private void upsertParameterLink(JSONObject link) throws Exception {
        JSONArray current = parameterLinks();
        JSONArray updated = new JSONArray();
        String id = link.getString("id");
        boolean replaced = false;
        for (int index = 0; index < current.length(); index++) {
            JSONObject existing = current.getJSONObject(index);
            if (id.equals(existing.optString("id"))) {
                updated.put(link);
                replaced = true;
            } else {
                updated.put(existing);
            }
        }
        if (!replaced) updated.put(link);
        applyAndPersistParameterLinks(updated);
    }

    private void removeParameterLink(String linkId) throws Exception {
        JSONArray current = parameterLinks();
        JSONArray updated = new JSONArray();
        boolean found = false;
        for (int index = 0; index < current.length(); index++) {
            JSONObject existing = current.getJSONObject(index);
            if (linkId.equals(existing.optString("id"))) {
                found = true;
            } else {
                updated.put(existing);
            }
        }
        if (!found) throw new IllegalArgumentException("Unknown MIDI parameter link " + linkId);
        applyAndPersistParameterLinks(updated);
    }

    private void applyAndPersistParameterLinks(JSONArray links) {
        if (!replaceParameterLinks(links.toString())) {
            throw new IllegalStateException("The audio runtime rejected the MIDI parameter links");
        }
        preferences.edit().putString("session.parameter_links", links.toString()).apply();
    }

    private void syncParameterLinksToRuntime() {
        if (!replaceParameterLinks(parameterLinks().toString())) {
            throw new IllegalStateException("The audio runtime rejected the saved MIDI parameter links");
        }
    }

    private void confirmSharedCommand(JSONObject envelope) throws Exception {
        nativeSessionRevision++;
        emitNativeSessionEvent("message", new JSONObject()
                .put("status", "command_applied")
                .put("client_id", envelope.getString("client_id"))
                .put("command_id", envelope.getLong("command_id"))
                .put("revision", nativeSessionRevision)
                .put("events", new JSONArray())
                .toString());
        emitSessionSnapshot();
    }

    private void emitPluginCatalogChanged() {
        try {
            emitNativeSessionEvent("message", new JSONObject()
                    .put("status", "plugin_catalog_changed")
                    .toString());
        } catch (Exception error) {
            Log.e("RackForge", "Could not publish plugin catalog change", error);
        }
    }

    private void finishPluginTransition() {
        engineStarting = false;
        emitPluginCatalogChanged();
    }

    private interface SharedCommandAction {
        void run() throws Exception;
    }

    private void runConfirmedSharedCommand(
            JSONObject envelope, SharedCommandAction action) {
        try {
            action.run();
            confirmSharedCommand(envelope);
        } catch (Throwable error) {
            Log.e("RackForge", "Shared UI command failed", error);
            emitSharedSessionError(error);
        }
    }

    private void setSharedActiveMode(String mode) {
        switch (mode) {
            case "play" -> showPlay();
            case "live" -> showLive();
            case "idle" -> showIdle();
            default -> throw new IllegalArgumentException("Unsupported Android mode " + mode);
        }
    }

    private void setSharedMasterLevel(int level) {
        if (!setNativeMasterLevel(level)) {
            throw new IllegalArgumentException("Master level must be between 0 and 1000.");
        }
        preferences.edit().putInt("session.master_level", level).apply();
    }

    private void setSharedMasterPan(int pan) {
        if (!setNativeMasterPan(pan)) {
            throw new IllegalArgumentException("Master pan must be between -1000 and 1000.");
        }
        preferences.edit().putInt("session.master_pan", pan).apply();
    }

    private void selectSharedPlugin(String instanceId) throws Exception {
        if (!"android-main".equals(instanceId)) {
            throw new IllegalArgumentException(
                    "Plugin instance is not available in this Android session: " + instanceId);
        }
        // Android exposes one replaceable PLAY instance. Reading its context validates that the
        // runtime has actually materialized the instance before acknowledging the selection.
        new JSONObject(pluginWebContext()).getJSONObject("instance");
    }

    private void handlePluginParameterSessionRequest(
            String operation, JSONObject request) {
        pluginParameterExecutor.execute(() -> {
            try {
                boolean isolatedState = "plugin_state_parameters".equals(operation)
                        || "set_plugin_state_parameter".equals(operation);
                if (isolatedState) {
                    request.put("plugin_store_root", pluginStoreRoot().getAbsolutePath());
                }
                String response = isolatedState
                        ? pluginStateCommand(operation, request.toString())
                        : pluginParameterCommand(operation, request.toString());
                if (response == null || response.isBlank()) {
                    throw new IllegalStateException(
                            "Portable runtime returned an empty parameter response");
                }
                // Parsing here prevents malformed native data from being forwarded as a
                // successful session response and leaving the Web request queue inconsistent.
                JSONObject validated = new JSONObject(response);
                emitNativeSessionEvent("message", validated.toString());
            } catch (Throwable error) {
                Log.e("RackForge", "Shared plugin parameter command failed", error);
                emitSharedSessionError(error);
            }
        });
    }

    private void handleMaterializePluginStateSessionRequest(JSONObject request) {
        pluginParameterExecutor.execute(() -> {
            try {
                String pluginId = request.getString("plugin_id");
                JSONObject plugin = installedPluginRecord(pluginId);
                if (plugin == null) {
                    throw new IllegalArgumentException(
                            "Rack Slot plugin is not installed: " + pluginId);
                }
                JSONObject params = new JSONObject()
                        .put("plugin_id", pluginId)
                        .put("package_root", plugin.getString("package_root"))
                        .put("data_root", pluginDataRoot().getAbsolutePath());
                if (request.has("sound_id")) {
                    params.put("sound_id", request.getString("sound_id"));
                }
                JSONObject state = new JSONObject(
                        pluginStateCommand("materialize", params.toString()));
                emitNativeSessionEvent("message", new JSONObject()
                        .put("status", "plugin_state_materialized")
                        .put("state", state)
                        .toString());
            } catch (Throwable error) {
                Log.e("RackForge", "Materializing Rack Slot plugin state failed", error);
                emitSharedSessionError(error);
            }
        });
    }

    /**
     * The programs of a plugin a Rack Slot holds. The session carries the
     * programs of the one plugin running; a Slot holding another asks here.
     */
    private void handlePluginCatalogSessionRequest(JSONObject request) {
        pluginParameterExecutor.execute(() -> {
            try {
                String pluginId = request.getString("plugin_id");
                JSONObject plugin = installedPluginRecord(pluginId);
                if (plugin == null) {
                    throw new IllegalArgumentException(
                            "Rack Slot plugin is not installed: " + pluginId);
                }
                JSONObject params = new JSONObject()
                        .put("plugin_id", pluginId)
                        .put("package_root", plugin.getString("package_root"))
                        .put("data_root", pluginDataRoot().getAbsolutePath());
                JSONObject catalog = new JSONObject(
                        pluginStateCommand("catalog", params.toString()));
                emitNativeSessionEvent("message", catalog
                        .put("status", "plugin_catalog")
                        .toString());
            } catch (Throwable error) {
                Log.e("RackForge", "Reading a Rack Slot plugin's programs failed", error);
                emitSharedSessionError(error);
            }
        });
    }

    private void emitSharedSessionError(Throwable error) {
        try {
            emitNativeSessionEvent("message", new JSONObject()
                    .put("status", "gateway_error")
                    .put("message", errorMessage(error))
                    .toString());
        } catch (Exception responseError) {
            Log.e("RackForge", "Could not encode shared session error", responseError);
        }
    }

    private static String errorMessage(Throwable error) {
        String message = error.getMessage();
        return message == null || message.isBlank() ? error.toString() : message;
    }

    private void acceptVirtualMidi(JSONObject request) throws Exception {
        String clientId = request.getString("client_id");
        if (!clientId.matches("[a-z0-9][a-z0-9._-]*")) {
            throw new IllegalArgumentException("Invalid virtual MIDI client identifier");
        }
        JSONObject message = request.getJSONObject("message");
        int status = message.getInt("status");
        int data1 = message.getInt("data1");
        int data2 = message.getInt("data2");
        if (data1 < 0 || data1 > 127 || data2 < 0 || data2 > 127) {
            throw new IllegalArgumentException("MIDI data bytes must be in 0..=127");
        }
        int kind = status & 0xF0;
        if (status < 0x80 || status > 0xBF
                || (kind != 0x80 && kind != 0x90 && (kind != 0xB0 || data1 != 64))) {
            throw new IllegalArgumentException(
                    "Touch controller accepts note and sustain messages only");
        }
        sendMidiMessage(status, data1, data2, 3);
        VirtualMidiClientState state = virtualMidiClients.computeIfAbsent(
                clientId, ignored -> new VirtualMidiClientState());
        synchronized (state) {
            int channel = status & 0x0F;
            state.channels.add(channel);
            int noteKey = channel << 8 | data1;
            if (kind == 0x90 && data2 != 0) state.notes.add(noteKey);
            else if (kind == 0x80 || (kind == 0x90 && data2 == 0)) {
                state.notes.remove(noteKey);
            }
        }
    }

    private void releaseVirtualMidi(String clientId) {
        VirtualMidiClientState state = virtualMidiClients.remove(clientId);
        if (state == null) return;
        synchronized (state) {
            for (int noteKey : state.notes) {
                int channel = noteKey >>> 8;
                int note = noteKey & 0x7F;
                sendMidiMessage(0x80 | channel, note, 0, 3);
            }
            Set<Integer> channels = state.channels.isEmpty()
                    ? Set.of(0) : new HashSet<>(state.channels);
            for (int channel : channels) {
                sendMidiMessage(0xB0 | channel, 64, 0, 3);
                sendMidiMessage(0xB0 | channel, 123, 0, 3);
                sendMidiMessage(0xB0 | channel, 120, 0, 3);
            }
        }
    }

    private void releaseAllVirtualMidi() {
        for (String clientId : new ArrayList<>(virtualMidiClients.keySet())) {
            releaseVirtualMidi(clientId);
        }
    }

    private static boolean isPluginProgramMethod(String method) {
        return "plugin.begin_program_edit".equals(method)
                || "plugin.edit_program_field".equals(method)
                || "plugin.set_program_name".equals(method)
                || "plugin.restore_program_preview".equals(method)
                || "plugin.save_program".equals(method)
                || "plugin.cancel_program".equals(method);
    }

    private void respondToPlugin(String requestId, boolean ok, String error) {
        respondToPlugin(requestId, ok, error, null);
    }

    private void respondToPlugin(String requestId, boolean ok, String error, Object result) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post(() -> respondToPlugin(requestId, ok, error, result));
            return;
        }
        try {
            JSONObject response = new JSONObject();
            response.put("protocol", "rackforge.plugin.web@1");
            response.put("kind", "response");
            response.put("request_id", requestId);
            response.put("ok", ok);
            if (error != null) response.put("error", error);
            if (result != null) response.put("result", result);
            sendPluginMessage(response.toString());
        } catch (Exception exception) {
            Log.e("RackForge", "Could not answer plugin Web message", exception);
        }
    }

    private String currentPluginWebContext() {
        try {
            JSONObject context = new JSONObject(pluginWebContext());
            context.put("surface", pluginWebSurface);
            return context.toString();
        } catch (Exception error) {
            Log.e("RackForge", "Could not build plugin Web context", error);
            return pluginWebContext();
        }
    }

    private String pluginResourceKind(String resourceId) {
        try {
            JSONArray resources = new JSONObject(pluginWebContext()).optJSONArray("resources");
            if (resources == null) return null;
            for (int index = 0; index < resources.length(); index++) {
                JSONObject resource = resources.getJSONObject(index);
                if (resourceId.equals(resource.optString("id"))) {
                    return resource.optString("kind", null);
                }
            }
        } catch (Exception error) {
            Log.e("RackForge", "Could not validate plugin resource", error);
        }
        return null;
    }

    private JSONArray pluginResourceBindings() throws Exception {
        JSONObject context = new JSONObject(pluginWebContext());
        String pluginId = context.getJSONObject("instance").getString("plugin_id");
        JSONArray declared = context.optJSONArray("resources");
        JSONArray bindings = new JSONArray();
        if (declared == null) return bindings;
        for (int index = 0; index < declared.length(); index++) {
            JSONObject resource = declared.getJSONObject(index);
            String resourceId = resource.getString("id");
            String grantId = preferences.getString(
                    "resource.binding." + pluginId + "." + resourceId, null);
            if (grantId == null || preferences.getString("resource.uri." + grantId, null) == null) continue;
            JSONObject grant = new JSONObject();
            grant.put("grant_id", grantId);
            grant.put("resource_id", resourceId);
            grant.put("display_name", preferences.getString(
                    "resource.name." + grantId, "Authorized storage"));
            grant.put("kind", preferences.getString(
                    "resource.kind." + grantId, resource.optString("kind", "directory")));
            bindings.put(grant);
        }
        return bindings;
    }

    private JSONArray pluginResourceStatus() throws Exception {
        JSONObject context = new JSONObject(pluginWebContext());
        String pluginId = context.getJSONObject("instance").getString("plugin_id");
        JSONArray declared = context.optJSONArray("resources");
        JSONArray statuses = new JSONArray();
        if (declared == null) return statuses;
        for (int index = 0; index < declared.length(); index++) {
            JSONObject resource = declared.getJSONObject(index);
            if (!"file".equals(resource.optString("kind"))) continue;
            String resourceId = resource.getString("id");
            boolean installed = preferences.getString(
                    "resource.active_entry." + pluginId + "." + resourceId, null) != null
                    && privatePluginResourceFile(pluginId, resourceId).isFile();
            JSONObject status = new JSONObject();
            status.put("resource_id", resourceId);
            status.put("installed", installed);
            statuses.put(status);
        }
        return statuses;
    }

    private JSONArray pluginResourceImportTargets(String resourceId) throws Exception {
        JSONObject context = new JSONObject(pluginWebContext());
        JSONArray declared = context.optJSONArray("resources");
        if (declared == null) return new JSONArray();
        for (int index = 0; index < declared.length(); index++) {
            JSONObject resource = declared.getJSONObject(index);
            if (resourceId.equals(resource.optString("id"))) {
                JSONArray targets = resource.optJSONArray("import_targets");
                return targets == null ? new JSONArray() : targets;
            }
        }
        return new JSONArray();
    }

    private JSONObject loadGrantedPluginResource(JSONObject params) throws Exception {
        String targetResourceId = params.getString("target_resource_id");
        String grantId = params.getString("grant_id");
        String entryId = params.isNull("entry_id")
                ? null : params.optString("entry_id", null);
        if (!"file".equals(pluginResourceKind(targetResourceId))) {
            throw new IllegalArgumentException("Target is not a declared file resource.");
        }
        String pluginId = new JSONObject(pluginWebContext())
                .getJSONObject("instance").getString("plugin_id");
        JSONArray importTargets = pluginResourceImportTargets(targetResourceId);
        if (importTargets.length() > 0) {
            File archive = copyGrantedResourceToPrivateData(
                    grantId, entryId, targetResourceId);
            JSONObject result;
            try {
                String imported = importPluginResourceArchive(
                        targetResourceId,
                        archive.getAbsolutePath(),
                        new File(pluginDataRoot(), "resources").getAbsolutePath());
                if (imported == null || imported.isBlank()) {
                    throw new IllegalStateException(
                            "Portable runtime could not import the resource archive");
                }
                result = new JSONObject(imported);
            } finally {
                if (archive.isFile() && !archive.delete()) {
                    Log.w("RackForge", "Could not remove temporary resource archive " + archive);
                }
            }
            JSONArray installedIds = result.optJSONArray("installed_resource_ids");
            if (installedIds == null || installedIds.length() == 0) {
                throw new IllegalStateException(
                        "The archive did not contain any recognized plugin resources");
            }
            rememberImportedResources(pluginId, grantId, installedIds);
            return publishPluginResourceUpdate(result);
        }

        File destination = privatePluginResourceFile(pluginId, targetResourceId);
        File backup = null;
        try {
            if (destination.isFile()) {
                backup = new File(destination.getParentFile(),
                        destination.getName() + ".backup-" + UUID.randomUUID());
                if (!destination.renameTo(backup)) {
                    throw new IllegalStateException(
                            "Could not preserve the previous plugin resource");
                }
            }
            File resource = copyGrantedResourceToPrivateData(
                    grantId, entryId, targetResourceId);
            int loadStatus = loadPluginResource(targetResourceId, resource.getAbsolutePath());
            if (loadStatus == 0) {
                throw new IllegalStateException("Portable runtime rejected the resource");
            }
            if (backup != null && backup.isFile() && !backup.delete()) {
                Log.w("RackForge", "Could not remove old plugin resource " + backup);
            }
            preferences.edit()
                    .putString("resource.active_grant." + pluginId + "." + targetResourceId,
                            grantId)
                    .putString("resource.active_entry." + pluginId + "." + targetResourceId,
                            entryId == null ? "__grant_root__" : entryId)
                    .apply();
            return publishPluginResourceUpdate(new JSONObject()
                    .put("stored", true)
                    .put("activated", loadStatus == 1));
        } catch (Throwable error) {
            if (backup != null && backup.isFile()) {
                if (destination.isFile() && !destination.delete()) {
                    Log.e("RackForge", "Could not discard rejected plugin resource "
                            + destination);
                } else if (!backup.renameTo(destination)) {
                    Log.e("RackForge", "Could not restore previous plugin resource " + backup);
                }
            } else if (destination.isFile() && !destination.delete()) {
                Log.e("RackForge", "Could not discard rejected plugin resource " + destination);
            }
            if (error instanceof Exception) throw (Exception) error;
            throw new RuntimeException(error);
        }
    }

    private JSONObject publishPluginResourceUpdate(JSONObject result) {
        if (!result.optBoolean("activated")) return result;
        rememberActivePluginSound();
        try {
            if (!keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath())) {
                Log.w("RackForge", "LITTLE could not refresh the plugin catalog after resource loading");
            }
        } catch (Throwable error) {
            Log.w("RackForge", "Could not refresh LITTLE after resource loading", error);
        }
        mainHandler.post(() -> {
            sendPluginMessage(currentPluginWebContext());
            refreshKeyLabDisplay();
            emitSessionSnapshot();
        });
        return result;
    }

    private void rememberImportedResources(
            String pluginId, String grantId, JSONArray installedIds) throws Exception {
        SharedPreferences.Editor editor = preferences.edit();
        for (int index = 0; index < installedIds.length(); index++) {
            String installedId = installedIds.getString(index);
            editor.putString(
                    "resource.active_grant." + pluginId + "." + installedId,
                    grantId);
            editor.putString(
                    "resource.active_entry." + pluginId + "." + installedId,
                    "__archive_import__");
        }
        editor.apply();
    }

    private LinearLayout buildTopBar() {
        LinearLayout bar = new LinearLayout(this);
        bar.setGravity(android.view.Gravity.CENTER_VERTICAL);
        bar.setPadding(dp(12), dp(8), dp(12), dp(8));
        bar.setBackgroundColor(0xFF0D202A);
        bar.setOnApplyWindowInsetsListener((view, insets) -> {
            int statusTop = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
                    ? insets.getInsets(WindowInsets.Type.statusBars()).top
                    : insets.getSystemWindowInsetTop();
            view.setPadding(dp(12), dp(8) + statusTop, dp(12), dp(8));
            return insets;
        });
        bar.addView(toolbarButton("☰", this::showMainMenu));
        ImageView mark = new ImageView(this);
        mark.setImageResource(R.drawable.rackforge_mark);
        mark.setContentDescription(null);
        mark.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        mark.setPadding(dp(2), dp(2), dp(2), dp(2));
        bar.addView(mark, new LinearLayout.LayoutParams(dp(32), dp(32)));
        TextView title = new TextView(this);
        // The zero-width space is the only intentional wrap opportunity in the
        // wordmark, keeping a narrow header readable as RACK / FORGE.
        title.setText("RACK\u200BFORGE");
        title.setTextColor(0xFF5CE2F5);
        int screenWidthDp = getResources().getConfiguration().screenWidthDp;
        title.setTextSize(screenWidthDp <= 380 ? 14 : screenWidthDp <= 440 ? 16 : 18);
        title.setMaxLines(2);
        title.setBreakStrategy(android.text.Layout.BREAK_STRATEGY_SIMPLE);
        title.setHyphenationFrequency(android.text.Layout.HYPHENATION_FREQUENCY_NONE);
        applyDisplayTypeface(title);
        title.setPadding(dp(8), 0, dp(12), 0);
        bar.addView(title, new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        activePluginLabel = new TextView(this);
        activePluginLabel.setText(activePluginDisplayName());
        activePluginLabel.setTextColor(0xFFB8CDD3);
        activePluginLabel.setPadding(dp(8), 0, dp(8), 0);
        activePluginLabel.setSingleLine(true);
        activePluginLabel.setEllipsize(android.text.TextUtils.TruncateAt.END);
        activePluginLabel.setMaxWidth(dp(screenWidthDp <= 380 ? 82 : 116));
        bar.addView(activePluginLabel);
        bar.addView(toolbarButton("⚙", view -> showSettingsDialog()));
        return bar;
    }

    private LinearLayout buildPlayToolbar() {
        playToolbar = new LinearLayout(this);
        playToolbar.setGravity(android.view.Gravity.CENTER_VERTICAL);
        playToolbar.setPadding(dp(16), dp(7), dp(12), dp(7));
        playToolbar.setBackgroundColor(0xFF081820);

        playContextLabel = new TextView(this);
        playContextLabel.setText("PLAY · " + activePluginDisplayName());
        playContextLabel.setTextColor(0xFFF2FAFC);
        playContextLabel.setTextSize(13);
        playContextLabel.setTypeface(null, android.graphics.Typeface.BOLD);
        playContextLabel.setSingleLine(true);
        playContextLabel.setEllipsize(android.text.TextUtils.TruncateAt.END);
        playToolbar.addView(playContextLabel, new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));

        Button select = toolbarButton("▦  Select plugin", view -> showPluginPickerDialog());
        select.setTextColor(0xFF5CE2F5);
        playToolbar.addView(select, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT));
        updateModeButtons();
        return playToolbar;
    }

    private void showPluginPickerDialog() {
        if (pluginPickerDialog != null && pluginPickerDialog.isShowing()) {
            pluginPickerDialog.dismiss();
        }
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(20), dp(22), dp(20), dp(28));
        scroll.addView(content);

        TextView title = new TextView(this);
        title.setText("Select plugin");
        title.setTextColor(0xFFF2FAFC);
        title.setTextSize(27);
        applyDisplayTypeface(title);
        content.addView(title);
        TextView subtitle = new TextView(this);
        subtitle.setText("Choose the instrument you want to play");
        subtitle.setTextColor(0xFF91A9B1);
        subtitle.setTextSize(13);
        subtitle.setPadding(0, dp(2), 0, dp(16));
        content.addView(subtitle);

        LinearLayout cards = new LinearLayout(this);
        cards.setOrientation(LinearLayout.VERTICAL);
        cards.addView(settingsValue("Status", "Loading installed plugins…"));
        content.addView(cards);

        AlertDialog dialog = new AlertDialog.Builder(this)
                .setView(scroll)
                .setPositiveButton("Close", null)
                .create();
        pluginPickerDialog = dialog;
        dialog.setOnDismissListener(unused -> {
            if (pluginPickerDialog == dialog) pluginPickerDialog = null;
        });
        dialog.setOnShowListener(unused -> styleFullHeightDialog(dialog));
        dialog.show();

        new Thread(() -> {
            try {
                JSONObject catalog = new JSONObject(installedPlugins(pluginStoreRoot().getAbsolutePath()));
                JSONArray plugins = catalog.getJSONArray("plugins");
                runOnUiThread(() -> renderPluginPickerCards(dialog, cards, plugins));
            } catch (Throwable error) {
                Log.e("RackForge", "Could not list Play instruments", error);
                runOnUiThread(() -> {
                    if (!dialog.isShowing()) return;
                    cards.removeAllViews();
                    cards.addView(settingsValue("Status", "Installed plugins are unavailable"));
                });
            }
        }, "rackforge-plugin-picker").start();
    }

    private void renderPluginPickerCards(AlertDialog dialog, LinearLayout cards, JSONArray plugins) {
        if (!dialog.isShowing()) return;
        try {
            cards.removeAllViews();
            for (int index = 0; index < plugins.length(); index++) {
                View card = pluginPickerCard(dialog, plugins.getJSONObject(index));
                LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                params.bottomMargin = dp(10);
                cards.addView(card, params);
            }
            if (plugins.length() == 0) {
                cards.addView(settingsValue("Status", "No plugins installed"));
            }
        } catch (Throwable error) {
            Log.e("RackForge", "Could not render plugin picker", error);
            cards.removeAllViews();
            cards.addView(settingsValue("Status", "Plugin list could not be rendered"));
        }
    }

    private View pluginPickerCard(AlertDialog dialog, JSONObject plugin) throws Exception {
        boolean active = plugin.optBoolean("active");
        boolean compatible = plugin.optBoolean("compatible");
        boolean chainable = plugin.optBoolean("chainable");
        String name = plugin.getString("plugin_name");
        String version = plugin.getString("version");

        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(android.view.Gravity.CENTER_VERTICAL);
        card.setPadding(dp(18), dp(16), dp(18), dp(16));
        card.setBackground(surface(active ? 0xFF153B46 : 0xFF10252E, 16,
                active ? 0xFF5CE2F5 : 0xFF244650, active ? 2 : 1));

        TextView title = new TextView(this);
        title.setText(name);
        title.setTextColor(compatible || chainable ? 0xFFF2FAFC : 0xFF718991);
        title.setTextSize(18);
        applyDisplayTypeface(title);
        title.setSingleLine(true);
        title.setEllipsize(android.text.TextUtils.TruncateAt.END);
        card.addView(title, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        TextView detail = new TextView(this);
        detail.setText(active ? "●  ACTIVE · " + versionLabel(version)
                : compatible ? "TAP TO SELECT · " + versionLabel(version)
                : chainable ? "EFFECT · ADD IT IN PLAY · " + versionLabel(version)
                : "UNAVAILABLE · " + versionLabel(version));
        detail.setTextColor(active ? 0xFF64DCB5
                : compatible || chainable ? 0xFF91A9B1 : 0xFFF27777);
        detail.setTextSize(11);
        detail.setPadding(0, dp(5), 0, 0);
        detail.setSingleLine(true);
        card.addView(detail, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        card.setAlpha(compatible || chainable ? 1f : 0.62f);
        card.setEnabled(compatible && !engineStarting);
        card.setContentDescription(name + " " + versionLabel(version) + (active ? ", active" : ""));
        if (compatible) {
            String root = plugin.getString("package_root");
            card.setOnClickListener(view -> {
                dialog.dismiss();
                if (active) {
                    showPlay();
                    webView.scrollTo(0, 0);
                } else {
                    activatePlugin(root, name, version);
                }
            });
        }
        return card;
    }

    private void updateModeButtons() {
        if (playToolbar != null) playToolbar.setVisibility(
                "play".equals(currentPage) ? View.VISIBLE : View.GONE);
        if (playContextLabel != null) playContextLabel.setText(
                "PLAY · " + activePluginDisplayName());
    }

    private Button toolbarButton(String text, android.view.View.OnClickListener listener) {
        Button button = new Button(this);
        button.setText(text);
        button.setTextColor(0xFFE2F2F5);
        button.setTextSize(14);
        button.setAllCaps(false);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setPadding(dp(12), 0, dp(12), 0);
        button.setBackground(surface(0xFF17313D, 10, 0, 0));
        button.setOnClickListener(listener);
        return button;
    }

    private void showMainMenu(View anchor) {
        Dialog menu = new Dialog(this);
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(20), dp(14), dp(20), dp(24));

        View handle = new View(this);
        handle.setBackground(surface(0xFF55727C, 3, 0, 0));
        LinearLayout.LayoutParams handleParams = new LinearLayout.LayoutParams(dp(42), dp(4));
        handleParams.gravity = android.view.Gravity.CENTER_HORIZONTAL;
        handleParams.bottomMargin = dp(18);
        panel.addView(handle, handleParams);

        TextView title = new TextView(this);
        title.setText("RackForge");
        title.setTextColor(0xFFF2FAFC);
        title.setTextSize(25);
        applyDisplayTypeface(title);
        panel.addView(title);
        TextView subtitle = new TextView(this);
        subtitle.setText("Instrument workspace");
        subtitle.setTextColor(0xFF91A9B1);
        subtitle.setTextSize(13);
        subtitle.setPadding(0, 0, 0, dp(18));
        panel.addView(subtitle);

        panel.addView(menuLabel("WORKSPACE"));
        panel.addView(menuAction("▶", "Play", "Play and edit the active instrument", () -> {
            menu.dismiss(); showPlay();
        }));
        panel.addView(menuAction("▦", "Live", "Performance rack, routes and hardware status", () -> {
            menu.dismiss(); showLive();
        }));
        panel.addView(menuAction("⌁", "Diagnostics", "Connected audio, MIDI and USB devices", () -> {
            menu.dismiss(); showDiagnostics();
        }));
        panel.addView(menuLabel("SYSTEM"));
        panel.addView(menuAction("⚙", "Audio & MIDI", "Output, latency, gain and controllers", () -> {
            menu.dismiss(); showSettingsDialog();
        }));
        if (pluginConfigWebEntry != null) {
            panel.addView(menuAction("◇", "Plugin settings", "Configure libraries and plugin resources", () -> {
                menu.dismiss(); showPluginConfig();
            }));
        }
        panel.addView(menuAction("＋", "Install plugin", "Choose a portable .rfplugin package", () -> {
            menu.dismiss(); choosePluginFile();
        }));
        panel.addView(menuAction("▤", "Installed plugins", "Manage versions and active instrument", () -> {
            menu.dismiss(); showInstalledPluginsDialog();
        }));
        panel.addView(menuAction("i", "About RackForge", "Version and runtime information", () -> {
            menu.dismiss(); showAbout();
        }));

        ScrollView scroll = new ScrollView(this);
        scroll.setBackground(surface(0xFF0D202A, 24, 0xFF2A4B57, 1));
        scroll.setFillViewport(false);
        scroll.setClipToPadding(false);
        scroll.setVerticalScrollBarEnabled(true);
        scroll.setScrollbarFadingEnabled(false);
        scroll.setOverScrollMode(View.OVER_SCROLL_IF_CONTENT_SCROLLS);
        scroll.addView(panel, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        menu.setContentView(scroll);
        Window window = menu.getWindow();
        if (window != null) {
            window.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            window.setDimAmount(0.72f);
            window.addFlags(android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            window.setGravity(android.view.Gravity.BOTTOM);
        }
        menu.setOnShowListener(unused -> {
            Window shown = menu.getWindow();
            if (shown == null) return;
            scroll.post(() -> {
                int maximumHeight = Math.round(
                        getResources().getDisplayMetrics().heightPixels * 0.92f);
                int contentHeight = panel.getMeasuredHeight();
                shown.setLayout(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        Math.min(contentHeight, maximumHeight));
            });
        });
        menu.show();
    }

    private TextView menuLabel(String text) {
        TextView label = new TextView(this);
        label.setText(text);
        label.setTextColor(0xFF5CE2F5);
        label.setTextSize(11);
        label.setTypeface(null, android.graphics.Typeface.BOLD);
        label.setPadding(dp(4), dp(14), 0, dp(6));
        return label;
    }

    private View menuAction(String icon, String title, String detail, Runnable action) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(android.view.Gravity.CENTER_VERTICAL);
        row.setPadding(dp(14), dp(10), dp(14), dp(10));
        row.setBackground(surface(0xFF112B36, 14, 0xFF234752, 1));
        LinearLayout.LayoutParams rowParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rowParams.bottomMargin = dp(8);
        row.setLayoutParams(rowParams);

        TextView glyph = new TextView(this);
        glyph.setText(icon);
        glyph.setTextColor(action == null ? 0xFF55727C : 0xFF5CE2F5);
        glyph.setTextSize(20);
        glyph.setGravity(android.view.Gravity.CENTER);
        glyph.setBackground(surface(0xFF173946, 12, 0, 0));
        row.addView(glyph, new LinearLayout.LayoutParams(dp(44), dp(44)));

        LinearLayout copy = new LinearLayout(this);
        copy.setOrientation(LinearLayout.VERTICAL);
        copy.setPadding(dp(14), 0, 0, 0);
        TextView heading = new TextView(this);
        heading.setText(title);
        heading.setTextColor(action == null ? 0xFF718991 : 0xFFF2FAFC);
        heading.setTextSize(16);
        applyDisplayTypeface(heading);
        copy.addView(heading);
        TextView description = new TextView(this);
        description.setText(detail);
        description.setTextColor(action == null ? 0xFF526A72 : 0xFF91A9B1);
        description.setTextSize(12);
        copy.addView(description);
        row.addView(copy, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        row.setAlpha(action == null ? 0.6f : 1f);
        row.setEnabled(action != null);
        if (action != null) row.setOnClickListener(view -> action.run());
        return row;
    }

    private void showFileMenu(View anchor) {
        PopupMenu menu = new PopupMenu(this, anchor);
        menu.getMenu().add("Install .rfplugin…").setOnMenuItemClickListener(item -> {
            choosePluginFile();
            return true;
        });
        menu.getMenu().add("Installed plugins").setOnMenuItemClickListener(item -> {
            showInstalledPluginsDialog();
            return true;
        });
        menu.show();
    }

    private void choosePluginFile() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("application/octet-stream");
        intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                "application/octet-stream", "application/zip", "application/x-zip-compressed"
        });
        startActivityForResult(intent, REQUEST_INSTALL_PLUGIN);
    }

    private void chooseClientResource(String requestId, JSONObject params) {
        if (pendingClientResourceRequestId != null) {
            respondNativeHost(requestId, false, 409,
                    "Another resource selection is already open.", null);
            return;
        }
        if (!"file".equals(params.optString("kind", "file"))) {
            respondNativeHost(requestId, false, 400,
                    "This Android picker currently selects files.", null);
            return;
        }
        pendingClientResourceRequestId = requestId;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivityForResult(intent, REQUEST_SELECT_CLIENT_RESOURCE);
    }

    private void chooseTextFile(String requestId) {
        if (pendingTextReadRequestId != null) {
            respondNativeHost(requestId, false, 409,
                    "Another preset import is already open.", null);
            return;
        }
        pendingTextReadRequestId = requestId;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                "application/vnd.rackforge.preset+json", "application/json",
                "text/plain", "application/octet-stream"
        });
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivityForResult(intent, REQUEST_READ_TEXT_FILE);
    }

    private void chooseTextFileDestination(String requestId, JSONObject params) {
        if (pendingTextWriteRequestId != null) {
            respondNativeHost(requestId, false, 409,
                    "Another preset export is already open.", null);
            return;
        }
        try {
            String fileName = params.getString("file_name");
            String content = params.getString("text");
            if (!fileName.endsWith(".rfpreset") || fileName.contains("/") || fileName.contains("\\")
                    || content.isEmpty()
                    || content.getBytes(StandardCharsets.UTF_8).length > 2 * 1024 * 1024) {
                throw new IllegalArgumentException("Preset export has an invalid name or size.");
            }
            pendingTextWriteRequestId = requestId;
            pendingTextWriteContent = content;
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(params.optString(
                    "mime_type", "application/vnd.rackforge.preset+json"));
            intent.putExtra(Intent.EXTRA_TITLE, fileName);
            startActivityForResult(intent, REQUEST_WRITE_TEXT_FILE);
        } catch (Throwable error) {
            respondNativeHost(requestId, false, 400,
                    error.getMessage() == null ? error.toString() : error.getMessage(), null);
        }
    }

    private void chooseNativePluginResource(String requestId, JSONObject params) {
        try {
            requireCurrentPlugin(params.getString("plugin_id"));
            choosePluginResource(requestId, params.getString("resource_id"), true);
        } catch (Throwable error) {
            respondNativeHost(requestId, false, 400,
                    error.getMessage() == null ? error.toString() : error.getMessage(), null);
        }
    }

    private void choosePluginResource(
            String requestId, String resourceId, boolean nativeHost) {
        if (pendingResourceRequestId != null) {
            respondPluginResourceSelection(requestId, nativeHost, false,
                    "Another resource selection is already open.", null);
            return;
        }
        String kind = pluginResourceKind(resourceId);
        if (!"directory".equals(kind) && !"file".equals(kind)) {
            respondPluginResourceSelection(requestId, nativeHost, false,
                    "Plugin resource has an unsupported kind.", null);
            return;
        }
        pendingResourceRequestId = requestId;
        pendingResourceId = resourceId;
        pendingResourceKind = kind;
        pendingResourceNativeHost = nativeHost;
        Intent intent;
        if ("directory".equals(kind)) {
            intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
            intent.addFlags(Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        } else {
            intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                    "application/zip", "application/octet-stream", "application/json",
                    "audio/midi", "audio/x-midi"
            });
        }
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
        startActivityForResult(intent, REQUEST_SELECT_PLUGIN_RESOURCE);
    }

    /**
     * A WebView opens no picker for <input type="file"> unless the app does:
     * without this, a plugin's "open a file" button (RF-5's LOAD FROM TAPE)
     * did nothing. Any type is offered -- a SysEx dump or a WAV recording often
     * has no MIME type the system recognises -- and the page checks what it
     * gets.
     */
    private WebChromeClient fileChoosingChromeClient() {
        return new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(
                    WebView view,
                    ValueCallback<Uri[]> callback,
                    FileChooserParams params) {
                if (pendingWebFileChooser != null) {
                    pendingWebFileChooser.onReceiveValue(null);
                }
                pendingWebFileChooser = callback;
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE,
                        params.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                try {
                    startActivityForResult(intent, REQUEST_WEB_FILE_CHOOSER);
                } catch (android.content.ActivityNotFoundException missing) {
                    pendingWebFileChooser = null;
                    callback.onReceiveValue(null);
                    Toast.makeText(MainActivity.this,
                            "No app on this device can choose a file.", Toast.LENGTH_LONG).show();
                }
                return true;
            }
        };
    }

    private static String safeDownloadName(String fileName) {
        String name = fileName == null ? "" : fileName.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_").trim();
        return name.isEmpty() ? "download" : name;
    }

    private void chooseDownloadDestination(String name, String type, byte[] bytes) {
        pendingDownloadBytes = bytes;
        pendingDownloadName = name;
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType(type);
        intent.putExtra(Intent.EXTRA_TITLE, name);
        try {
            startActivityForResult(intent, REQUEST_SAVE_DOWNLOAD);
        } catch (android.content.ActivityNotFoundException missing) {
            pendingDownloadBytes = null;
            pendingDownloadName = null;
            Toast.makeText(this, "No app on this device can save a file.", Toast.LENGTH_LONG).show();
        }
    }

    private void finishDownloadSave(int resultCode, Intent data) {
        byte[] bytes = pendingDownloadBytes;
        String name = pendingDownloadName;
        pendingDownloadBytes = null;
        pendingDownloadName = null;
        if (bytes == null || resultCode != RESULT_OK || data == null || data.getData() == null) return;
        Uri destination = data.getData();
        new Thread(() -> {
            try (java.io.OutputStream output = getContentResolver().openOutputStream(destination, "wt")) {
                if (output == null) throw new java.io.IOException("The destination cannot be written.");
                output.write(bytes);
                runOnUiThread(() -> Toast.makeText(this, "Saved " + name, Toast.LENGTH_SHORT).show());
            } catch (Throwable error) {
                Log.e("RackForge", "Could not save a plugin's file", error);
                runOnUiThread(() -> Toast.makeText(this,
                        "Could not save " + name, Toast.LENGTH_LONG).show());
            }
        }, "rackforge-save-download").start();
    }

    private void finishWebFileChooser(int resultCode, Intent data) {
        ValueCallback<Uri[]> callback = pendingWebFileChooser;
        pendingWebFileChooser = null;
        if (callback == null) return;
        if (resultCode != RESULT_OK || data == null) {
            callback.onReceiveValue(null);
            return;
        }
        ClipData clip = data.getClipData();
        Uri[] chosen;
        if (clip != null && clip.getItemCount() > 0) {
            chosen = new Uri[clip.getItemCount()];
            for (int index = 0; index < chosen.length; index++) {
                chosen[index] = clip.getItemAt(index).getUri();
            }
        } else if (data.getData() != null) {
            chosen = new Uri[] { data.getData() };
        } else {
            chosen = null;
        }
        callback.onReceiveValue(chosen);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQUEST_WEB_FILE_CHOOSER) {
            finishWebFileChooser(resultCode, data);
            return;
        }
        if (requestCode == REQUEST_SAVE_DOWNLOAD) {
            finishDownloadSave(resultCode, data);
            return;
        }
        if (requestCode == REQUEST_READ_TEXT_FILE) {
            finishTextFileRead(resultCode, data);
            return;
        }
        if (requestCode == REQUEST_WRITE_TEXT_FILE) {
            finishTextFileWrite(resultCode, data);
            return;
        }
        if (requestCode == REQUEST_SELECT_CLIENT_RESOURCE) {
            finishClientResourceSelection(resultCode, data);
            return;
        }
        if (requestCode == REQUEST_SELECT_PLUGIN_RESOURCE) {
            finishPluginResourceSelection(resultCode, data);
            return;
        }
        if (requestCode != REQUEST_INSTALL_PLUGIN || resultCode != RESULT_OK || data == null) return;
        Uri uri = data.getData();
        if (uri == null) return;
        try {
            int flags = data.getFlags();
            if ((flags & Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION) != 0
                    && (flags & Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0) {
                getContentResolver().takePersistableUriPermission(
                        uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
            }
        } catch (SecurityException ignored) {
            // The temporary read grant remains valid for this immediate import.
        }
        importPlugin(uri);
    }

    private void finishTextFileRead(int resultCode, Intent data) {
        String requestId = pendingTextReadRequestId;
        pendingTextReadRequestId = null;
        if (requestId == null) return;
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            respondNativeHost(requestId, false, 400, "Preset import was cancelled.", null);
            return;
        }
        Uri uri = data.getData();
        new Thread(() -> {
            try (InputStream input = getContentResolver().openInputStream(uri);
                 ByteArrayOutputStream output = new ByteArrayOutputStream()) {
                if (input == null) {
                    throw new IllegalArgumentException("Selected preset cannot be opened.");
                }
                byte[] buffer = new byte[16 * 1024];
                int read;
                while ((read = input.read(buffer)) >= 0) {
                    output.write(buffer, 0, read);
                    if (output.size() > 2 * 1024 * 1024) {
                        throw new IllegalArgumentException("Selected preset is larger than 2 MiB.");
                    }
                }
                if (output.size() == 0) {
                    throw new IllegalArgumentException("Selected preset is empty.");
                }
                JSONObject result = new JSONObject()
                        .put("file_name", selectedFileName(uri))
                        .put("text", new String(output.toByteArray(), StandardCharsets.UTF_8));
                respondNativeHost(requestId, true, 200, null, result);
            } catch (Throwable error) {
                respondNativeHost(requestId, false, 400,
                        error.getMessage() == null ? error.toString() : error.getMessage(), null);
            }
        }, "rackforge-preset-reader").start();
    }

    private void finishTextFileWrite(int resultCode, Intent data) {
        String requestId = pendingTextWriteRequestId;
        String content = pendingTextWriteContent;
        pendingTextWriteRequestId = null;
        pendingTextWriteContent = null;
        if (requestId == null) return;
        if (resultCode != RESULT_OK || data == null || data.getData() == null || content == null) {
            respondNativeHost(requestId, false, 400, "Preset export was cancelled.", null);
            return;
        }
        Uri uri = data.getData();
        new Thread(() -> {
            try (java.io.OutputStream output = getContentResolver().openOutputStream(uri, "wt")) {
                if (output == null) {
                    throw new IllegalArgumentException("Preset destination cannot be opened.");
                }
                output.write(content.getBytes(StandardCharsets.UTF_8));
                output.flush();
                respondNativeHost(requestId, true, 200, null,
                        new JSONObject().put("saved", true));
            } catch (Throwable error) {
                respondNativeHost(requestId, false, 400,
                        error.getMessage() == null ? error.toString() : error.getMessage(), null);
            }
        }, "rackforge-preset-writer").start();
    }

    private void finishClientResourceSelection(int resultCode, Intent data) {
        String requestId = pendingClientResourceRequestId;
        pendingClientResourceRequestId = null;
        if (requestId == null) return;
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            respondNativeHost(requestId, false, 400,
                    "Resource selection was cancelled by the user.", null);
            return;
        }
        Uri uri = data.getData();
        String selectedName = selectedFileName(uri);
        String displayName = selectedName == null || selectedName.isBlank()
                ? "Selected file" : selectedName;
        new Thread(() -> {
            File temporary = null;
            try {
                cleanupExpiredClientResources();
                temporary = copyClientResourceToPrivateCache(uri);
                String selectionId = UUID.randomUUID().toString();
                clientResourceSelections.put(selectionId,
                        new ClientResourceSelection(temporary, displayName));
                JSONObject selection = new JSONObject()
                        .put("selection_id", selectionId)
                        .put("display_name", displayName)
                        .put("kind", "file")
                        .put("size", temporary.length())
                        .put("source", "client_upload")
                        .put("expires_in_seconds", CLIENT_RESOURCE_TTL_MS / 1000L);
                respondNativeHost(requestId, true, 200, null, selection);
            } catch (Throwable error) {
                if (temporary != null && temporary.isFile() && !temporary.delete()) {
                    Log.w("RackForge", "Could not remove failed resource import " + temporary);
                }
                respondNativeHost(requestId, false, 400,
                        error.getMessage() == null ? error.toString() : error.getMessage(), null);
            }
        }, "rackforge-client-resource-picker").start();
    }

    private void finishPluginResourceSelection(int resultCode, Intent data) {
        String requestId = pendingResourceRequestId;
        String resourceId = pendingResourceId;
        String kind = pendingResourceKind;
        boolean nativeHost = pendingResourceNativeHost;
        pendingResourceRequestId = null;
        pendingResourceId = null;
        pendingResourceKind = null;
        pendingResourceNativeHost = false;
        if (requestId == null) return;
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            respondPluginResourceSelection(requestId, nativeHost, false,
                    "Resource selection was cancelled by the user.", null);
            return;
        }
        Uri uri = data.getData();
        try {
            int flags = data.getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION;
            if (flags != 0) getContentResolver().takePersistableUriPermission(uri, flags);

            JSONObject context = new JSONObject(pluginWebContext());
            String pluginId = context.getJSONObject("instance").getString("plugin_id");
            String bindingKey = "resource.binding." + pluginId + "." + resourceId;
            String grantId = preferences.getString(bindingKey, null);
            String uriKey = grantId == null ? null : "resource.uri." + grantId;
            if (grantId == null || !uri.toString().equals(preferences.getString(uriKey, null))) {
                grantId = UUID.randomUUID().toString();
                uriKey = "resource.uri." + grantId;
            }
            String displayName = selectedResourceName(uri, kind);
            preferences.edit()
                    .putString(bindingKey, grantId)
                    .putString(uriKey, uri.toString())
                    .putString("resource.kind." + grantId, kind)
                    .putString("resource.name." + grantId, displayName)
                    .apply();

            JSONObject grant = new JSONObject();
            grant.put("grant_id", grantId);
            grant.put("resource_id", resourceId);
            grant.put("display_name", displayName);
            grant.put("kind", kind);
            respondPluginResourceSelection(requestId, nativeHost, true, null, grant);
        } catch (Throwable error) {
            Log.e("RackForge", "Could not authorize plugin resource", error);
            respondPluginResourceSelection(requestId, nativeHost, false,
                    error.getMessage() == null ? error.toString() : error.getMessage(), null);
        }
    }

    private void respondPluginResourceSelection(String requestId, boolean nativeHost,
            boolean ok, String error, JSONObject grant) {
        if (nativeHost) {
            respondNativeHost(requestId, ok, ok ? 200 : 400, error, grant);
        } else {
            respondToPlugin(requestId, ok, error, grant);
        }
    }

    private String selectedResourceName(Uri uri, String kind) {
        Uri document = uri;
        if ("directory".equals(kind)) {
            try {
                document = DocumentsContract.buildDocumentUriUsingTree(
                        uri, DocumentsContract.getTreeDocumentId(uri));
            } catch (Exception ignored) {
                // Some providers expose a useful name directly on the tree URI.
            }
        }
        String name = selectedFileName(document);
        return name == null || name.isBlank() ? "Authorized storage" : name;
    }

    private JSONArray pluginResourceEntries(String grantId, String parentId) throws Exception {
        boolean owned = false;
        JSONArray bindings = pluginResourceBindings();
        for (int index = 0; index < bindings.length(); index++) {
            if (grantId.equals(bindings.getJSONObject(index).optString("grant_id"))) {
                owned = true;
                break;
            }
        }
        if (!owned) throw new IllegalArgumentException("Resource grant belongs to another plugin");
        String treeText = preferences.getString("resource.uri." + grantId, null);
        if (treeText == null || !"directory".equals(
                preferences.getString("resource.kind." + grantId, null))) {
            throw new IllegalArgumentException("Unknown directory grant");
        }
        Uri treeUri = Uri.parse(treeText);
        Uri parentUri;
        if (parentId == null) {
            parentUri = DocumentsContract.buildDocumentUriUsingTree(
                    treeUri, DocumentsContract.getTreeDocumentId(treeUri));
        } else {
            String parentText = preferences.getString(
                    "resource.entry." + grantId + "." + parentId, null);
            if (parentText == null) throw new IllegalArgumentException("Unknown resource entry");
            parentUri = Uri.parse(parentText);
        }
        String parentDocumentId = DocumentsContract.getDocumentId(parentUri);
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(
                treeUri, parentDocumentId);
        String[] projection = new String[] {
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_SIZE,
                DocumentsContract.Document.COLUMN_LAST_MODIFIED
        };
        JSONArray entries = new JSONArray();
        SharedPreferences.Editor entryHandles = preferences.edit();
        try (Cursor cursor = getContentResolver().query(children, projection, null, null, null)) {
            if (cursor == null) throw new IllegalStateException("Storage provider returned no entries");
            int idColumn = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID);
            int nameColumn = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME);
            int mimeColumn = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE);
            int sizeColumn = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_SIZE);
            int modifiedColumn = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_LAST_MODIFIED);
            while (cursor.moveToNext()) {
                String documentId = cursor.getString(idColumn);
                Uri documentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, documentId);
                String entryId = UUID.nameUUIDFromBytes(
                        documentUri.toString().getBytes(StandardCharsets.UTF_8)).toString();
                boolean directory = DocumentsContract.Document.MIME_TYPE_DIR.equals(
                        cursor.getString(mimeColumn));
                entryHandles.putString(
                        "resource.entry." + grantId + "." + entryId,
                        documentUri.toString());
                JSONObject entry = new JSONObject();
                entry.put("id", entryId);
                entry.put("parent_id", parentId == null ? JSONObject.NULL : parentId);
                entry.put("name", cursor.getString(nameColumn));
                entry.put("kind", directory ? "directory" : "file");
                entry.put("size", cursor.isNull(sizeColumn) ? JSONObject.NULL : cursor.getLong(sizeColumn));
                entry.put("modified_unix_ms", cursor.isNull(modifiedColumn)
                        ? JSONObject.NULL : cursor.getLong(modifiedColumn));
                entry.put("lazy", directory);
                entry.put("can_read", true);
                entries.put(entry);
            }
        }
        entryHandles.apply();
        return entries;
    }

    private void importPlugin(Uri uri) {
        String displayName = selectedFileName(uri);
        if (displayName == null || !displayName.toLowerCase(Locale.ROOT).endsWith(".rfplugin")) {
            Toast.makeText(this, "Choose a file ending in .rfplugin", Toast.LENGTH_LONG).show();
            return;
        }
        Toast.makeText(this, "Validating " + displayName + "…", Toast.LENGTH_SHORT).show();
        new Thread(() -> {
            File temporary = null;
            try {
                temporary = copyPluginToPrivateCache(uri);
                String descriptorText = installPluginPackage(
                        temporary.getAbsolutePath(), pluginStoreRoot().getAbsolutePath());
                JSONObject descriptor = new JSONObject(descriptorText);
                String installedName = descriptor.getString("plugin_name");
                String version = descriptor.getString("version");
                boolean alreadyInstalled = descriptor.optBoolean("already_installed");
                keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
                refreshKeyLabDisplay();
                runOnUiThread(() -> {
                    Toast.makeText(this,
                            installedName + " " + versionLabel(version) +
                                    (alreadyInstalled ? " is already installed" : " installed"),
                            Toast.LENGTH_LONG).show();
                    showInstalledPluginsDialog();
                });
            } catch (Throwable error) {
                Log.e("RackForge", "Portable plugin installation failed", error);
                runOnUiThread(() -> new AlertDialog.Builder(this)
                        .setTitle("Plugin was not installed")
                        .setMessage(error.getMessage() == null ? error.toString() : error.getMessage())
                        .setPositiveButton("Close", null)
                        .show());
            } finally {
                if (temporary != null && temporary.isFile() && !temporary.delete()) {
                    Log.w("RackForge", "Could not remove temporary plugin import " + temporary);
                }
            }
        }, "rackforge-plugin-install").start();
    }

    private JSONObject installSelectedClientResource(String selectionId) throws Exception {
        cleanupExpiredClientResources();
        ClientResourceSelection selection = clientResourceSelections.remove(selectionId);
        if (selection == null || !selection.file.isFile()) {
            throw new IllegalArgumentException("The resource selection is missing or expired.");
        }
        try {
            if (selection.file.length() > MAX_PLUGIN_BYTES) {
                throw new IllegalArgumentException(
                        "The plugin exceeds the 512 MB package limit.");
            }
            String descriptorText = installPluginPackage(
                    selection.file.getAbsolutePath(), pluginStoreRoot().getAbsolutePath());
            JSONObject descriptor = new JSONObject(descriptorText);
            keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
            refreshKeyLabDisplay();
            return new JSONObject()
                    .put("plugin_id", descriptor.getString("plugin_id"))
                    .put("version", descriptor.getString("version"))
                    .put("already_installed", descriptor.optBoolean("already_installed"))
                    .put("activation_required", true);
        } finally {
            if (selection.file.isFile() && !selection.file.delete()) {
                Log.w("RackForge", "Could not remove consumed resource " + selection.file);
            }
        }
    }

    private JSONObject inspectSelectedClientResource(String selectionId) throws Exception {
        cleanupExpiredClientResources();
        ClientResourceSelection selection = clientResourceSelections.get(selectionId);
        if (selection == null || !selection.file.isFile()) {
            throw new IllegalArgumentException("The resource selection is missing or expired.");
        }
        if (selection.file.length() > MAX_PLUGIN_BYTES) {
            throw new IllegalArgumentException("The plugin exceeds the 512 MB package limit.");
        }
        JSONObject inspection = new JSONObject(inspectPluginFile(
                selection.file.getAbsolutePath(), pluginStoreRoot().getAbsolutePath()));
        inspection.put("selection_id", selectionId);
        return inspection;
    }

    private void releaseSelectedClientResource(String selectionId) {
        ClientResourceSelection selection = clientResourceSelections.remove(selectionId);
        if (selection != null && selection.file.isFile() && !selection.file.delete()) {
            Log.w("RackForge", "Could not remove cancelled resource " + selection.file);
        }
    }

    private void cleanupExpiredClientResources() {
        long cutoff = System.currentTimeMillis() - CLIENT_RESOURCE_TTL_MS;
        for (Map.Entry<String, ClientResourceSelection> entry
                : clientResourceSelections.entrySet()) {
            ClientResourceSelection selection = entry.getValue();
            if (selection.createdAtMs >= cutoff
                    || !clientResourceSelections.remove(entry.getKey(), selection)) continue;
            if (selection.file.isFile() && !selection.file.delete()) {
                Log.w("RackForge", "Could not remove expired resource " + selection.file);
            }
        }
    }

    private String selectedFileName(Uri uri) {
        try (Cursor cursor = getContentResolver().query(
                uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) return cursor.getString(0);
        } catch (Exception error) {
            Log.w("RackForge", "Could not read selected plugin name", error);
        }
        return uri.getLastPathSegment();
    }

    private File copyPluginToPrivateCache(Uri uri) throws Exception {
        File temporary = File.createTempFile("rackforge-import-", ".rfplugin", getCacheDir());
        long total = 0;
        try (InputStream input = getContentResolver().openInputStream(uri);
             FileOutputStream output = new FileOutputStream(temporary)) {
            if (input == null) throw new IllegalStateException("The selected file cannot be opened");
            byte[] buffer = new byte[64 * 1024];
            int read;
            while ((read = input.read(buffer)) >= 0) {
                total += read;
                if (total > MAX_PLUGIN_BYTES) {
                    throw new IllegalStateException("The plugin exceeds the 512 MB package limit");
                }
                output.write(buffer, 0, read);
            }
            if (total == 0) throw new IllegalStateException("The selected plugin is empty");
            output.flush();
            output.getFD().sync();
        } catch (Throwable error) {
            if (temporary.isFile() && !temporary.delete()) temporary.deleteOnExit();
            throw error;
        }
        return temporary;
    }

    private File copyClientResourceToPrivateCache(Uri uri) throws Exception {
        File temporary = File.createTempFile("rackforge-resource-", ".upload", getCacheDir());
        long total = 0;
        try (InputStream input = getContentResolver().openInputStream(uri);
             FileOutputStream output = new FileOutputStream(temporary)) {
            if (input == null) throw new IllegalStateException("The selected file cannot be opened");
            byte[] buffer = new byte[64 * 1024];
            int read;
            while ((read = input.read(buffer)) >= 0) {
                total += read;
                if (total > MAX_CLIENT_RESOURCE_BYTES) {
                    throw new IllegalStateException("The resource exceeds the 2 GB host limit");
                }
                output.write(buffer, 0, read);
            }
            if (total == 0) throw new IllegalStateException("The selected file is empty");
            output.flush();
            output.getFD().sync();
        } catch (Throwable error) {
            if (temporary.isFile() && !temporary.delete()) temporary.deleteOnExit();
            throw error;
        }
        return temporary;
    }

    private File copyGrantedResourceToPrivateData(
            String grantId, String entryId, String targetResourceId) throws Exception {
        boolean owned = false;
        JSONArray bindings = pluginResourceBindings();
        for (int index = 0; index < bindings.length(); index++) {
            if (grantId.equals(bindings.getJSONObject(index).optString("grant_id"))) {
                owned = true;
                break;
            }
        }
        if (!owned) throw new IllegalArgumentException("Resource grant belongs to another plugin");
        String uriText;
        if (entryId == null) {
            if (!"file".equals(preferences.getString("resource.kind." + grantId, null))) {
                throw new IllegalArgumentException("A directory grant requires a file entry");
            }
            uriText = preferences.getString("resource.uri." + grantId, null);
        } else {
            uriText = preferences.getString(
                    "resource.entry." + grantId + "." + entryId, null);
        }
        if (uriText == null) throw new IllegalArgumentException("Unknown resource entry");
        JSONObject context = new JSONObject(pluginWebContext());
        String pluginId = context.getJSONObject("instance").getString("plugin_id");
        String safeResource = targetResourceId.replaceAll("[^A-Za-z0-9._-]", "_");
        File destination = privatePluginResourceFile(pluginId, targetResourceId);
        File directory = destination.getParentFile();
        if (!directory.mkdirs() && !directory.isDirectory()) {
            throw new IllegalStateException("Could not create private resource directory");
        }
        File temporary = File.createTempFile(safeResource + "-", ".tmp", directory);
        long total = 0;
        try (InputStream input = getContentResolver().openInputStream(Uri.parse(uriText));
             FileOutputStream output = new FileOutputStream(temporary)) {
            if (input == null) throw new IllegalStateException("The selected resource cannot be opened");
            byte[] buffer = new byte[64 * 1024];
            int read;
            while ((read = input.read(buffer)) >= 0) {
                total += read;
                if (total > MAX_PLUGIN_BYTES) {
                    throw new IllegalStateException("The resource exceeds the 512 MB limit");
                }
                output.write(buffer, 0, read);
            }
            if (total == 0) throw new IllegalStateException("The selected resource is empty");
            output.flush();
            output.getFD().sync();
        } catch (Throwable error) {
            if (temporary.isFile() && !temporary.delete()) temporary.deleteOnExit();
            throw error;
        }
        if (destination.exists() && !destination.delete()) {
            throw new IllegalStateException("Could not replace the previous plugin resource");
        }
        if (!temporary.renameTo(destination)) {
            throw new IllegalStateException("Could not activate the copied plugin resource");
        }
        return destination;
    }

    private File privatePluginResourceFile(String pluginId, String resourceId) {
        String safePlugin = pluginId.replaceAll("[^A-Za-z0-9._-]", "_");
        String safeResource = resourceId.replaceAll("[^A-Za-z0-9._-]", "_");
        return new File(pluginDataRoot(),
                "resources/" + safePlugin + "/" + safeResource + ".resource");
    }

    // Official plugins ship as immutable .rfplugin assets. Every package is
    // installed idempotently; a newly introduced plugin starts enabled, while
    // later app updates preserve an explicit user disable.
    private void ensureBundledPlugins() throws Exception {
        String[] assets = getAssets().list("bundled-plugins");
        if (assets == null || assets.length == 0) {
            Log.i("RackForge", "No bundled plugin in this build");
            return;
        }
        java.util.Arrays.sort(assets);
        java.util.Set<String> knownPlugins = new java.util.HashSet<>();
        JSONObject before = new JSONObject(installedPlugins(pluginStoreRoot().getAbsolutePath()));
        JSONArray installedBefore = before.getJSONArray("plugins");
        for (int index = 0; index < installedBefore.length(); index++) {
            knownPlugins.add(installedBefore.getJSONObject(index).getString("plugin_id"));
        }
        boolean changed = false;
        for (String asset : assets) {
            if (!asset.toLowerCase(Locale.ROOT).endsWith(".rfplugin")) continue;
            java.io.File temporary = java.io.File.createTempFile(
                    "rackforge-bundled-", ".rfplugin", getCacheDir());
            try (java.io.InputStream in = getAssets().open("bundled-plugins/" + asset);
                 java.io.OutputStream out = new java.io.FileOutputStream(temporary)) {
                byte[] buffer = new byte[65536];
                int read;
                while ((read = in.read(buffer)) > 0) out.write(buffer, 0, read);
            }
            try {
                JSONObject descriptor = new JSONObject(installBundledPluginPackage(
                        temporary.getAbsolutePath(), pluginStoreRoot().getAbsolutePath()));
                String pluginId = descriptor.getString("plugin_id");
                boolean known = knownPlugins.contains(pluginId);
                if (!known && !setInstalledPluginEnabled(
                        pluginId, pluginStoreRoot().getAbsolutePath(), true)) {
                    throw new IllegalStateException("Could not enable bundled plugin " + pluginId);
                }
                knownPlugins.add(pluginId);
                changed |= !descriptor.optBoolean("already_installed") || !known;
                Log.i("RackForge", "Bundled plugin " + pluginId + " "
                        + descriptor.optString("version")
                        + (descriptor.optBoolean("already_installed")
                        ? " already installed" : " installed"));
            } finally {
                if (!temporary.delete() && temporary.exists()) temporary.deleteOnExit();
            }
        }
        if (changed) keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
    }

    // The install inbox: `adb push` a package into
    // Android/data/org.rackforge.android/files/install/ and restart the app
    // -- the same job --install-plugin / --install-controller do on the
    // desktop. Files ending in .rfplugin install as instruments; directories
    // carrying rackforge-controller.toml install as controllers. Installed
    // entries are consumed (deleted) so the inbox stays a queue.
    private void processInstallInbox() {
        java.io.File inbox = new java.io.File(getExternalFilesDir(null), "install");
        java.io.File[] entries = inbox.listFiles();
        if (entries == null) return;
        for (java.io.File entry : entries) {
            try {
                if (entry.isFile() && entry.getName().endsWith(".rfplugin")) {
                    JSONObject descriptor = new JSONObject(installPluginPackage(
                            entry.getAbsolutePath(), pluginStoreRoot().getAbsolutePath()));
                    Log.i("RackForge", "Inbox plugin installed: "
                            + descriptor.optString("plugin_name") + " "
                            + descriptor.optString("version"));
                    entry.delete();
                    keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
                } else if (entry.isDirectory()
                        && new java.io.File(entry, "rackforge-controller.toml").isFile()) {
                    JSONObject result = new JSONObject(controllerInstallDirectory(
                            controllerStoreRoot(), entry.getAbsolutePath()));
                    Log.i("RackForge", "Inbox controller installed: "
                            + result.optString("id", entry.getName()) + " "
                            + result.optString("version", ""));
                    deleteRecursively(entry);
                }
            } catch (Throwable error) {
                Log.e("RackForge", "Inbox install failed for " + entry.getName(), error);
            }
        }
    }

    private void deleteRecursively(java.io.File file) {
        java.io.File[] children = file.listFiles();
        if (children != null) {
            for (java.io.File child : children) deleteRecursively(child);
        }
        file.delete();
    }

    private String controllerStoreRoot() {
        return new java.io.File(getFilesDir(), "controllers").getAbsolutePath();
    }

    private void showInstalledPluginsDialog() {
        try {
            if (installedPluginsDialog != null && installedPluginsDialog.isShowing()) {
                installedPluginsDialog.dismiss();
            }
            JSONObject catalog = new JSONObject(installedPlugins(pluginStoreRoot().getAbsolutePath()));
            JSONArray plugins = catalog.getJSONArray("plugins");
            ScrollView scroll = new ScrollView(this);
            LinearLayout content = new LinearLayout(this);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(dp(20), dp(22), dp(20), dp(26));
            scroll.addView(content);

            TextView title = new TextView(this);
            title.setText("Installed plugins");
            title.setTextColor(0xFFF2FAFC);
            title.setTextSize(27);
            applyDisplayTypeface(title);
            content.addView(title);
            TextView subtitle = new TextView(this);
            subtitle.setText("Portable packages are immutable by plugin ID and version");
            subtitle.setTextColor(0xFF91A9B1);
            subtitle.setPadding(0, dp(2), 0, dp(14));
            content.addView(subtitle);

            Button install = toolbarButton("＋  Install .rfplugin", view -> {
                if (installedPluginsDialog != null) installedPluginsDialog.dismiss();
                choosePluginFile();
            });
            install.setTextColor(0xFF5CE2F5);
            LinearLayout.LayoutParams installParams = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, dp(48));
            installParams.bottomMargin = dp(14);
            content.addView(install, installParams);

            if (plugins.length() == 0) {
                content.addView(settingsValue("Status", "No portable plugins installed"));
            }
            for (int index = 0; index < plugins.length(); index++) {
                JSONObject plugin = plugins.getJSONObject(index);
                content.addView(installedPluginCard(plugin));
            }
            try {
                JSONObject controllerCatalog =
                        new JSONObject(controllerCatalog(controllerStoreRoot()));
                JSONArray controllers = controllerCatalog.getJSONArray("controllers");
                if (controllers.length() > 0) {
                    content.addView(settingsHeading("Controllers"));
                    for (int index = 0; index < controllers.length(); index++) {
                        content.addView(controllerCard(controllers.getJSONObject(index)));
                    }
                }
            } catch (Throwable error) {
                Log.w("RackForge", "Could not list controllers", error);
            }
            JSONArray warnings = catalog.optJSONArray("warnings");
            if (warnings != null && warnings.length() > 0) {
                TextView warning = settingsHeading("Store warnings");
                content.addView(warning);
                for (int index = 0; index < warnings.length(); index++) {
                    content.addView(settingsValue("Package", warnings.getString(index)));
                }
            }

            AlertDialog dialog = new AlertDialog.Builder(this)
                    .setView(scroll)
                    .setPositiveButton("Close", null)
                    .create();
            installedPluginsDialog = dialog;
            dialog.setOnDismissListener(unused -> {
                if (installedPluginsDialog == dialog) installedPluginsDialog = null;
            });
            dialog.setOnShowListener(unused -> styleFullHeightDialog(dialog));
            dialog.show();
        } catch (Throwable error) {
            Log.e("RackForge", "Could not list installed plugins", error);
            Toast.makeText(this, error.getMessage(), Toast.LENGTH_LONG).show();
        }
    }

    private View controllerCard(JSONObject controller) throws Exception {
        LinearLayout card = settingsCard();
        LinearLayout headerRow = new LinearLayout(this);
        headerRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView name = settingsHeading(controller.getString("name"));
        LinearLayout.LayoutParams nameParams = new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        headerRow.addView(name, nameParams);
        TextView tag = new TextView(this);
        tag.setText("CONTROLLER");
        tag.setTextSize(10);
        tag.setTextColor(0xFF0A1418);
        tag.setBackgroundColor(0xFFF3BC7C);
        tag.setPadding(dp(8), dp(2), dp(8), dp(2));
        headerRow.addView(tag);
        card.addView(headerRow);
        card.addView(settingsValue("Version", controller.getString("version")
                + " · " + controller.getString("trust")));
        card.addView(settingsValue("Runtime", controller.getString("runtime")
                + " · " + controller.getInt("devices") + " device profile(s)"));
        Button configure = button("Configure");
        String controllerId = controller.getString("id");
        configure.setOnClickListener(view -> showControllerConfigDialog(controllerId));
        card.addView(configure);
        return card;
    }

    // The generic controller panel: derived from the package's settings
    // schema, exactly like the desktop's /controllers/{id} page.
    private void showControllerConfigDialog(String controllerId) {
        try {
            JSONObject catalog = new JSONObject(controllerCatalog(controllerStoreRoot()));
            JSONArray controllers = catalog.getJSONArray("controllers");
            JSONObject controller = null;
            for (int index = 0; index < controllers.length(); index++) {
                if (controllers.getJSONObject(index).getString("id").equals(controllerId)) {
                    controller = controllers.getJSONObject(index);
                }
            }
            if (controller == null) return;
            ScrollView scroll = new ScrollView(this);
            LinearLayout content = new LinearLayout(this);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(dp(20), dp(22), dp(20), dp(26));
            scroll.addView(content);
            TextView title = new TextView(this);
            title.setText(controller.getString("name"));
            title.setTextColor(0xFFF2FAFC);
            title.setTextSize(24);
            applyDisplayTypeface(title);
            content.addView(title);
            TextView subtitle = new TextView(this);
            subtitle.setText("Settings apply live to the hardware");
            subtitle.setTextColor(0xFF91A9B1);
            subtitle.setPadding(0, dp(2), 0, dp(12));
            content.addView(subtitle);
            JSONArray settings = controller.getJSONArray("settings");
            if (settings.length() == 0) {
                content.addView(settingsValue("Status", "This controller exposes no settings yet"));
            }
            for (int index = 0; index < settings.length(); index++) {
                JSONObject setting = settings.getJSONObject(index);
                if ("color".equals(setting.getString("kind"))) {
                    content.addView(colorSettingCard(controllerId, setting));
                } else {
                    content.addView(settingsValue(setting.getString("name"),
                            setting.getString("value")));
                }
            }
            AlertDialog dialog = new AlertDialog.Builder(this)
                    .setView(scroll)
                    .setPositiveButton("Close", null)
                    .create();
            dialog.setOnShowListener(unused -> styleFullHeightDialog(dialog));
            dialog.show();
        } catch (Throwable error) {
            Log.e("RackForge", "Could not open controller settings", error);
            Toast.makeText(this, error.getMessage(), Toast.LENGTH_LONG).show();
        }
    }

    private View colorSettingCard(String controllerId, JSONObject setting) throws Exception {
        LinearLayout card = settingsCard();
        card.addView(settingsHeading(setting.getString("name")));
        int initialColor = Integer.parseInt(setting.getString("value").substring(1), 16);
        View preview = new View(this);
        preview.setBackgroundColor(0xFF000000 | initialColor);
        LinearLayout.LayoutParams previewParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(34));
        previewParams.topMargin = dp(6);
        previewParams.bottomMargin = dp(8);
        card.addView(preview, previewParams);
        SeekBar[] channels = new SeekBar[3];
        String[] channelNames = {"Red", "Green", "Blue"};
        int[] shifts = {16, 8, 0};
        for (int channel = 0; channel < 3; channel++) {
            SeekBar bar = new SeekBar(this);
            bar.setMax(255);
            bar.setProgress((initialColor >> shifts[channel]) & 0xFF);
            channels[channel] = bar;
            card.addView(settingsControl(channelNames[channel], bar));
        }
        String settingId = setting.getString("id");
        SeekBar.OnSeekBarChangeListener listener = new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar bar, int progress, boolean fromUser) {
                int color = (channels[0].getProgress() << 16)
                        | (channels[1].getProgress() << 8)
                        | channels[2].getProgress();
                preview.setBackgroundColor(0xFF000000 | color);
                if (!fromUser) return;
                String hex = String.format(Locale.ROOT, "#%06x", color);
                // The hardware repaint is ~44 SysEx messages; settle for a
                // quiet 200 ms before sending, exactly like the desktop.
                if (pendingControllerApply[0] != null) {
                    mainHandler.removeCallbacks(pendingControllerApply[0]);
                }
                pendingControllerApply[0] = () -> {
                    try {
                        JSONObject values = new JSONObject();
                        values.put(settingId, hex);
                        JSONObject response = new JSONObject(controllerApplySettings(
                                controllerStoreRoot(), controllerId, values.toString()));
                        JSONArray plan = response.optJSONArray("plan");
                        if (plan != null) {
                            sendControllerPlanToKeyLab(plan.toString(), midiGeneration);
                        }
                    } catch (Throwable error) {
                        Log.e("RackForge", "Could not apply controller setting", error);
                    }
                };
                mainHandler.postDelayed(pendingControllerApply[0], 200);
            }
            @Override public void onStartTrackingTouch(SeekBar bar) { }
            @Override public void onStopTrackingTouch(SeekBar bar) { }
        };
        for (SeekBar bar : channels) bar.setOnSeekBarChangeListener(listener);
        return card;
    }

    private View installedPluginCard(JSONObject plugin) throws Exception {
        LinearLayout card = settingsCard();
        TextView name = settingsHeading(plugin.getString("plugin_name"));
        card.addView(name);
        String latestVersion = plugin.getString("version");
        card.addView(settingsValue("Latest version", versionLabel(latestVersion)));
        card.addView(settingsValue("Package", plugin.getString("plugin_id")));
        boolean active = plugin.optBoolean("active");
        boolean compatible = plugin.optBoolean("compatible");
        String activeVersion = plugin.isNull("active_version")
                ? null : plugin.optString("active_version", null);
        JSONArray installed = plugin.optJSONArray("installed_versions");
        if (installed != null && installed.length() > 1) {
            List<String> versionNames = new ArrayList<>();
            for (int index = 0; index < installed.length(); index++) {
                versionNames.add(versionLabel(installed.getString(index)));
            }
            card.addView(settingsValue("Installed versions", String.join(" · ", versionNames)));
        }
        String status = active ? "Active"
                : activeVersion != null ? "Update available · active " + versionLabel(activeVersion)
                : compatible ? "Ready" : "Installed · incompatible";
        card.addView(settingsValue("Status", status));
        if (!compatible) {
            card.addView(settingsValue("Reason", plugin.optString("incompatibility", "Unsupported plugin")));
        }
        Button activate = button(active ? "Open in Play" : activeVersion != null ? "Activate latest" : "Activate");
        activate.setEnabled(compatible);
        String root = plugin.getString("package_root");
        String pluginName = plugin.getString("plugin_name");
        String version = plugin.getString("version");
        activate.setOnClickListener(view -> {
            if (installedPluginsDialog != null) installedPluginsDialog.dismiss();
            if (active) showPlay();
            else activatePlugin(root, pluginName, version);
        });
        card.addView(activate, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        if (active && pluginConfigWebEntry != null) {
            Button configure = button("Configure plugin");
            configure.setOnClickListener(view -> {
                if (installedPluginsDialog != null) installedPluginsDialog.dismiss();
                showPluginConfig();
            });
            card.addView(configure, new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        }
        Button remove = button("Remove plugin");
        remove.setTextColor(0xFFFF8794);
        remove.setOnClickListener(view -> {
            boolean[] cleanup = {false, false};
            new AlertDialog.Builder(this)
                    .setTitle("Remove " + pluginName + "?")
                    .setMultiChoiceItems(new String[] {
                            "Delete RackForge presets",
                            "Delete imported resources and plugin data"
                    }, cleanup, (dialog, which, checked) -> cleanup[which] = checked)
                    .setNegativeButton("Cancel", null)
                    .setPositiveButton("Remove", (dialog, which) -> {
                        if (installedPluginsDialog != null) installedPluginsDialog.dismiss();
                        new Thread(() -> {
                            try {
                                uninstallPluginPackage(
                                        plugin.getString("plugin_id"),
                                        cleanup[0],
                                        cleanup[1]);
                                runOnUiThread(() -> Toast.makeText(this,
                                        pluginName + " removed", Toast.LENGTH_LONG).show());
                            } catch (Throwable error) {
                                Log.e("RackForge", "Could not remove plugin", error);
                                runOnUiThread(() -> new AlertDialog.Builder(this)
                                        .setTitle("Could not remove " + pluginName)
                                        .setMessage(error.getMessage() == null
                                                ? error.toString() : error.getMessage())
                                        .setPositiveButton("Close", null)
                                        .show());
                            }
                        }, "rackforge-plugin-uninstall").start();
                    })
                    .show();
        });
        card.addView(remove, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        return card;
    }

    private void styleFullHeightDialog(AlertDialog dialog) {
        Window window = dialog.getWindow();
        if (window == null) return;
        window.setBackgroundDrawable(surface(0xFF0A1B24, 24, 0xFF2A4B57, 1));
        window.setDimAmount(0.72f);
        window.addFlags(android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        window.setGravity(android.view.Gravity.BOTTOM);
        window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT,
                (int) (getResources().getDisplayMetrics().heightPixels * 0.92f));
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(0xFF5CE2F5);
    }

    private File pluginStoreRoot() {
        return new File(getFilesDir(), "plugin-store");
    }

    private File pluginDataRoot() {
        File external = getExternalFilesDir(null);
        if (external == null) throw new IllegalStateException("External app storage unavailable");
        File data = new File(external, "data");
        if (!data.mkdirs() && !data.isDirectory()) {
            throw new IllegalStateException("Cannot create plugin data root");
        }
        return data;
    }

    private void refreshActivePluginMetadata() throws Exception {
        pluginPackageRoot = new File(pluginPackageRoot());
        pluginWebEntry = pluginWebEntry();
        JSONObject context = new JSONObject(pluginWebContext());
        JSONObject instance = context.getJSONObject("instance");
        activePluginName = instance.getString("plugin_name");
        activePluginVersion = instance.optString("plugin_version", "");
        pluginConfigWebEntry = instance.optString("config_web_entry", null);
    }

    private void rememberActivePluginSound() {
        try {
            JSONObject instance = new JSONObject(pluginWebContext()).getJSONObject("instance");
            String pluginId = instance.getString("plugin_id");
            String soundId = instance.optString("selected_sound_id", "");
            if (!soundId.isBlank()) {
                preferences.edit()
                        .putString("plugin.selected_sound." + pluginId, soundId)
                        .apply();
            }
        } catch (Throwable error) {
            Log.w("RackForge", "Could not persist the active plugin sound", error);
        }
    }

    private void restorePersistedPluginSound() {
        String preferenceKey = null;
        try {
            JSONObject instance = new JSONObject(pluginWebContext()).getJSONObject("instance");
            String pluginId = instance.getString("plugin_id");
            preferenceKey = "plugin.selected_sound." + pluginId;
            String savedSoundId = preferences.getString(preferenceKey, null);
            if (savedSoundId == null || savedSoundId.isBlank()) {
                rememberActivePluginSound();
                return;
            }
            JSONArray sounds = instance.optJSONArray("sounds");
            boolean available = false;
            if (sounds != null) {
                for (int index = 0; index < sounds.length(); index++) {
                    if (savedSoundId.equals(sounds.getJSONObject(index).optString("id"))) {
                        available = true;
                        break;
                    }
                }
            }
            if (!available || !restorePluginSound(savedSoundId)) {
                preferences.edit().remove(preferenceKey).apply();
                Log.w("RackForge", "Saved plugin sound is unavailable: " + savedSoundId);
                rememberActivePluginSound();
            }
        } catch (Throwable error) {
            if (preferenceKey != null) preferences.edit().remove(preferenceKey).apply();
            Log.w("RackForge", "Could not restore the saved plugin sound", error);
        }
    }

    private void activatePlugin(String root, String name, String version) {
        if (engineStarting) {
            Toast.makeText(this, "RackForge is already changing plugins", Toast.LENGTH_SHORT).show();
            return;
        }
        engineStarting = true;
        // Choosing PLAY's plugin ends LIVE: the Rack comes off the stage
        // before the engine it plays in is replaced.
        if ("live".equals(currentPage)) leaveLive();
        currentPage = "play";
        pluginWebSurface = "play";
        // PLAY owns plugin replacement. Navigating through the generic engine-state page would
        // overwrite currentSharedRoute with Home, so a successful activation returned there.
        Log.i("RackForge", "Loading " + name + ": activating portable plugin "
                + versionLabel(version));
        navigateSharedUi("/play");
        emitSessionSnapshot();
        new Thread(() -> {
            File previousRoot = pluginPackageRoot;
            String previousEntry = pluginWebEntry;
            String previousConfigEntry = pluginConfigWebEntry;
            String previousName = activePluginName;
            String previousVersion = activePluginVersion;
            boolean restored = false;
            try {
                releaseMidiNotes();
                stopNativeAudio();
                audioRunning = false;
                if (!activateInstalledPlugin(root, pluginStoreRoot().getAbsolutePath(),
                        pluginDataRoot().getAbsolutePath())) {
                    throw new IllegalStateException("The runtime rejected the selected plugin");
                }
                refreshActivePluginMetadata();
                restoreActivePluginResources();
                restorePersistedPluginSound();
                restorePersistedPlayChain();
                if (!keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath())) {
                    throw new IllegalStateException("The controller plugin catalog could not be synchronized");
                }
                startAudio();
                refreshKeyLabDisplay();
                preferences.edit().putString("plugin.active_root", pluginPackageRoot.getAbsolutePath()).apply();
                runOnUiThread(() -> {
                    finishPluginTransition();
                    if (activePluginLabel != null) activePluginLabel.setText(activePluginDisplayName());
                    restoreVisiblePage();
                    Toast.makeText(this, activePluginDisplayName() + " active",
                            Toast.LENGTH_LONG).show();
                });
                return;
            } catch (Throwable error) {
                Log.e("RackForge", "Plugin activation failed", error);
                if (previousRoot != null) {
                    try {
                        if (!activateInstalledPlugin(previousRoot.getAbsolutePath(),
                                pluginStoreRoot().getAbsolutePath(), pluginDataRoot().getAbsolutePath())) {
                            throw new IllegalStateException("The previous plugin could not be restored");
                        }
                        pluginPackageRoot = previousRoot;
                        pluginWebEntry = previousEntry;
                        pluginConfigWebEntry = previousConfigEntry;
                        activePluginName = previousName;
                        activePluginVersion = previousVersion;
                        restoreActivePluginResources();
                        restorePersistedPluginSound();
                        restorePersistedPlayChain();
                        keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
                        startAudio();
                        refreshKeyLabDisplay();
                        restored = true;
                    } catch (Throwable rollbackError) {
                        error.addSuppressed(rollbackError);
                        Log.e("RackForge", "Plugin activation rollback failed", rollbackError);
                    }
                }
                boolean finalRestored = restored;
                runOnUiThread(() -> {
                    finishPluginTransition();
                    if (activePluginLabel != null) activePluginLabel.setText(activePluginDisplayName());
                    if (finalRestored) showPlay();
                    else showEngineState("Plugin activation failed", "The audio engine must be restarted");
                    new AlertDialog.Builder(this)
                            .setTitle("Could not activate " + name)
                            .setMessage(error.getMessage() == null ? error.toString() : error.getMessage())
                            .setPositiveButton("Close", null)
                            .show();
                });
            }
        }, "rackforge-plugin-activate").start();
    }

    /**
     * Loads a LIVE location -- a Rack, a Song Part, a Setlist entry -- with
     * every Slot: the native engine builds the whole Rack beside PLAY's
     * voice and plays it in its place. The library records the Rack as
     * loaded only once it is on stage; a load that fails leaves what was
     * playing and says why. The web and LITTLE both come here; `envelope`
     * is null for LITTLE, which is told through a toast.
     */
    private void activateLiveTarget(JSONObject envelope, JSONObject location) {
        if (engineStarting) {
            failLiveTarget(envelope, new IllegalStateException(
                    "RackForge is still changing plugins; try again in a moment"));
            return;
        }
        engineStarting = true;
        new Thread(() -> {
            try {
                JSONObject loaded = new JSONObject(liveCommand(
                        pluginDataRoot().getAbsolutePath(), new JSONObject()
                                .put("kind", "load")
                                .put("location", location)
                                .put("package_roots", installedPackageRoots())
                                .toString()));
                Log.i("RackForge", "LIVE_RACK_LOADED rack=" + loaded.optString("rack_id")
                        + " slots=" + loaded.optJSONArray("slots"));
                runOnUiThread(() -> {
                    currentPage = "live";
                    syncControllerActiveMode("live", true);
                    updateModeButtons();
                    refreshKeyLabDisplay();
                });
                if (envelope != null) confirmSharedCommand(envelope);
                else emitSessionSnapshot();
            } catch (Throwable error) {
                Log.e("RackForge", "Loading the LIVE target failed", error);
                failLiveTarget(envelope, error);
            } finally {
                engineStarting = false;
            }
        }, "rackforge-live-load").start();
    }

    /**
     * A Rack being edited, heard as it stands: every Slot, on stage in place
     * of what was playing, without being recorded as the loaded Rack. The
     * editor puts back what was playing when it closes.
     */
    private void previewRack(JSONObject envelope, JSONObject rack) {
        rackPreviewExecutor.execute(() -> {
            if (engineStarting) {
                failLiveTarget(envelope, new IllegalStateException(
                        "RackForge is still changing plugins; try again in a moment"));
                return;
            }
            try {
                liveCommand(pluginDataRoot().getAbsolutePath(), new JSONObject()
                        .put("kind", "preview")
                        .put("rack", rack)
                        .put("package_roots", installedPackageRoots())
                        .toString());
                if (envelope != null) confirmSharedCommand(envelope);
            } catch (Throwable error) {
                Log.e("RackForge", "Previewing the Rack failed", error);
                failLiveTarget(envelope, error);
            }
        });
    }

    private void failLiveTarget(JSONObject envelope, Throwable error) {
        if (envelope != null) {
            emitSharedSessionError(error);
            return;
        }
        String message = error.getMessage() == null ? error.toString() : error.getMessage();
        runOnUiThread(() -> Toast.makeText(this, "Could not load: " + message,
                Toast.LENGTH_LONG).show());
    }

    /**
     * Leaving LIVE: the Rack comes off the stage and PLAY's voice, which the
     * Rack played beside and never touched, is what sounds again.
     */
    private void leaveLive() {
        try {
            liveCommand(pluginDataRoot().getAbsolutePath(),
                    new JSONObject().put("kind", "deactivate").toString());
        } catch (Throwable error) {
            Log.w("RackForge", "Could not take the LIVE Rack off the stage", error);
        }
    }

    private void deactivatePlugin(String pluginId) {
        if (engineStarting) return;
        engineStarting = true;
        new Thread(() -> {
            boolean wasCurrent = false;
            try {
                try {
                    String current = new JSONObject(pluginWebContext())
                            .getJSONObject("instance").getString("plugin_id");
                    wasCurrent = pluginId.equals(current);
                } catch (Throwable ignored) {
                    // No current plugin is a valid state.
                }
                if (wasCurrent) {
                    releaseAllVirtualMidi();
                    releaseMidiNotes();
                    audioRunning = false;
                    stopNativeAudio();
                    stopService(new Intent(this, AudioEngineService.class));
                }
                int status = deactivateInstalledPlugin(
                        pluginId, pluginStoreRoot().getAbsolutePath());
                if (status == 0) {
                    throw new IllegalStateException(
                            "The native runtime rejected plugin deactivation.");
                }
                if (wasCurrent) {
                    preferences.edit().remove("plugin.active_root").apply();
                    pluginPackageRoot = null;
                    pluginWebEntry = null;
                    pluginConfigWebEntry = null;
                    activePluginName = "No plugin";
                    activePluginVersion = "";
                    currentPage = "idle";
                }
                keyLabSyncPlugins(pluginStoreRoot().getAbsolutePath());
                boolean finalWasCurrent = wasCurrent;
                runOnUiThread(() -> {
                    finishPluginTransition();
                    if (activePluginLabel != null) {
                        activePluginLabel.setText(activePluginDisplayName());
                    }
                    if (finalWasCurrent) showIdle();
                    else emitSessionSnapshot();
                });
            } catch (Throwable error) {
                Log.e("RackForge", "Plugin deactivation failed", error);
                runOnUiThread(() -> {
                    finishPluginTransition();
                    new AlertDialog.Builder(this)
                            .setTitle("Could not deactivate plugin")
                            .setMessage(error.getMessage() == null
                                    ? error.toString() : error.getMessage())
                            .setPositiveButton("Close", null)
                            .show();
                });
            }
        }, "rackforge-plugin-deactivate").start();
    }

    private void showViewMenu(View anchor) {
        PopupMenu menu = new PopupMenu(this, anchor);
        menu.getMenu().add("Play").setOnMenuItemClickListener(item -> { showPlay(); return true; });
        menu.getMenu().add("Live").setOnMenuItemClickListener(item -> { showLive(); return true; });
        menu.getMenu().add("Audio & MIDI Settings").setOnMenuItemClickListener(item -> { showSettingsDialog(); return true; });
        menu.getMenu().add("Diagnostics").setOnMenuItemClickListener(item -> { showDiagnostics(); return true; });
        menu.getMenu().add("Reload UI").setOnMenuItemClickListener(item -> {
            if ("diagnostics".equals(currentPage)) renderDiagnostics();
            else if ("live".equals(currentPage)) showLive();
            else if ("plugin-config".equals(currentPage)) showPluginConfig();
            else showPlay();
            return true;
        });
        menu.show();
    }

    private void showHelpMenu(View anchor) {
        PopupMenu menu = new PopupMenu(this, anchor);
        menu.getMenu().add("About RackForge").setOnMenuItemClickListener(item -> { showAbout(); return true; });
        menu.show();
    }

    private void showAbout() {
        new AlertDialog.Builder(this)
                .setTitle("About RackForge")
                .setMessage("RackForge Android " + BuildConfig.VERSION_NAME
                        + "\nPortable .rfplugin runtime\nRust + Wasmtime + AAudio")
                .setPositiveButton("Close", null)
                .show();
    }

    /**
     * Refresh native pages after an Activity resume or an asynchronous engine event without
     * reloading the plugin CONFIG WebView. A document picker pauses the Activity; reloading that
     * WebView here would destroy the pending select_resource promise before onActivityResult can
     * deliver the selected grant.
     */
    private void restoreVisiblePage() {
        navigateSharedUi(currentSharedRoute);
        emitSessionSnapshot();
    }

    private void rememberSharedUiRoute(String route) {
        if (route == null || !route.matches(
                "^/(?:|play|live|controller|plugins(?:/[^/?#]+)?|settings|diagnostics|about)$")) {
            Log.w("RackForge", "Ignoring unsupported shared UI route " + route);
            return;
        }
        currentSharedRoute = route;
        if (route.startsWith("/plugins/")) {
            currentPage = "plugin-config";
            pluginWebSurface = "config";
        } else if ("/play".equals(route)) {
            currentPage = "play";
            pluginWebSurface = "play";
        } else if ("/live".equals(route)) {
            currentPage = "live";
            pluginWebSurface = "play";
        } else if ("/controller".equals(route)) {
            pluginWebSurface = "play";
        } else if ("/diagnostics".equals(route)) {
            currentPage = "diagnostics";
            pluginWebSurface = "play";
        } else if ("plugin-config".equals(currentPage)) {
            currentPage = "live".equals(
                    preferences.getString("session.active_mode", "play")) ? "live" : "play";
            pluginWebSurface = "play";
        }
    }

    private void navigateSharedUi(String route) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post(() -> navigateSharedUi(route));
            return;
        }
        currentSharedRoute = route;
        if (!sharedUiReady) {
            if (!SHARED_UI_URL.equals(webView.getUrl())) webView.loadUrl(SHARED_UI_URL);
            return;
        }
        String encoded = JSONObject.quote(route);
        webView.evaluateJavascript(
                "history.pushState({},''," + encoded + ");"
                        + "window.dispatchEvent(new PopStateEvent('popstate'));", null);
    }

    private void syncControllerActiveMode(String mode, boolean persist) {
        try {
            if (!keyLabSyncActiveMode(mode)) {
                Log.w("RackForge", "LITTLE could not synchronize active mode " + mode);
                return;
            }
            if (persist) {
                preferences.edit().putString("session.active_mode", mode).apply();
            }
        } catch (Throwable error) {
            Log.w("RackForge", "LITTLE active mode synchronization failed", error);
        }
    }

    private void showPlay() {
        boolean fromLive = "live".equals(currentPage);
        if (fromLive) leaveLive();
        currentPage = "play";
        pluginWebSurface = "play";
        syncControllerActiveMode("play", true);
        updateModeButtons();
        navigateSharedUi("/play");
        emitSessionSnapshot();
    }

    private void showPluginConfig() {
        if (pluginConfigWebEntry == null) return;
        currentPage = "plugin-config";
        pluginWebSurface = "config";
        syncControllerActiveMode("play", true);
        updateModeButtons();
        navigateSharedUi("/plugins/android-main");
        emitSessionSnapshot();
    }

    private void showIdle() {
        if ("live".equals(currentPage)) leaveLive();
        currentPage = "idle";
        syncControllerActiveMode("idle", false);
        updateModeButtons();
        navigateSharedUi("/");
        emitSessionSnapshot();
    }

    private void showLive() {
        currentPage = "live";
        syncControllerActiveMode("live", true);
        updateModeButtons();
        navigateSharedUi("/live");
        emitSessionSnapshot();
    }

    private void showEngineState(String title, String detail) {
        Log.i("RackForge", title + ": " + detail);
        navigateSharedUi("/");
        emitSessionSnapshot();
    }

    private void showDiagnostics() {
        currentPage = "diagnostics";
        updateModeButtons();
        renderDiagnostics();
    }

    private void showSettingsDialog() {
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(20), dp(22), dp(20), dp(28));
        scroll.addView(content);

        TextView title = new TextView(this);
        title.setText("Audio & MIDI");
        title.setTextColor(0xFFF2FAFC);
        title.setTextSize(27);
        applyDisplayTypeface(title);
        content.addView(title);
        TextView subtitle = new TextView(this);
        subtitle.setText("Configure the real-time engine and connected hardware");
        subtitle.setTextColor(0xFF91A9B1);
        subtitle.setTextSize(13);
        subtitle.setPadding(0, dp(2), 0, dp(14));
        content.addView(subtitle);

        Button refreshDevices = toolbarButton("↻  Refresh devices", view -> {});
        refreshDevices.setTextColor(0xFF5CE2F5);
        LinearLayout.LayoutParams refreshParams = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(48));
        refreshParams.bottomMargin = dp(14);
        content.addView(refreshDevices, refreshParams);

        LinearLayout audioCard = settingsCard();
        content.addView(audioCard);
        audioCard.addView(settingsHeading("Audio output"));
        audioCard.addView(settingsValue("Driver", "AAudio · native callback"));

        Spinner output = new Spinner(this);
        ArrayAdapter<AudioOutputChoice> outputs = new ArrayAdapter<>(this,
                android.R.layout.simple_spinner_item, new ArrayList<>(audioOutputChoices));
        outputs.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        output.setAdapter(outputs);
        int outputIndex = 0;
        for (int index = 0; index < audioOutputChoices.size(); index++) {
            if (audioOutputChoices.get(index).key.equals(selectedAudioDeviceKey)) outputIndex = index;
        }
        output.setSelection(outputIndex);
        audioCard.addView(settingsControl("Output device", output));

        Spinner latency = new Spinner(this);
        latency.setAdapter(new ArrayAdapter<>(this, android.R.layout.simple_spinner_dropdown_item,
                new String[] {latencyLabel(0), latencyLabel(1), latencyLabel(2)}));
        latency.setSelection(latencyMode);
        audioCard.addView(settingsControl("Buffer", latency));
        try {
            JSONObject status = new JSONObject(nativeAudioStatus());
            int actualRate = status.optInt("sample_rate", SAMPLE_RATE);
            int burst = status.optInt("frames_per_burst", 0);
            int buffer = status.optInt("buffer_size_frames", 0);
            int xruns = status.optInt("xruns", 0);
            double averageUs = status.optDouble("average_callback_us", 0.0);
            double maximumUs = status.optDouble("maximum_callback_us", 0.0);
            double load = status.optDouble("callback_load_percent", 0.0);
            long droppedMidi = status.optLong("midi_dropped_events", 0);
            long lockMisses = status.optLong("engine_lock_misses", 0);
            long renderErrors = status.optLong("render_errors", 0);
            long queueUnderruns = status.optLong("render_queue_underruns", 0);
            int queuedFrames = status.optInt("render_queue_frames", 0);
            long nonfiniteSamples = status.optLong("nonfinite_samples", 0);
            long clippedSamples = status.optLong("clipped_samples", 0);
            audioCard.addView(settingsValue("Stream", actualRate + " Hz · " + burst + " frames/burst"));
            audioCard.addView(settingsValue("Buffer", buffer + " frames · " + xruns + " xruns"));
            audioCard.addView(settingsValue("AAudio callback", String.format(Locale.ROOT,
                    "%.1f%% · avg %.0f µs · max %.0f µs", load, averageUs, maximumUs)));
            audioCard.addView(settingsValue("Render queue", queuedFrames + " frames · "
                    + queueUnderruns + " underruns"));
            audioCard.addView(settingsValue("Audio continuity", lockMisses + " lock misses · "
                    + renderErrors + " render errors"));
            audioCard.addView(settingsValue("Signal integrity", nonfiniteSamples + " invalid · "
                    + clippedSamples + " clipped samples"));
            audioCard.addView(settingsValue("MIDI queue", droppedMidi == 0
                    ? "No dropped events" : droppedMidi + " dropped events"));
        } catch (Exception ignored) {
            audioCard.addView(settingsValue("Stream", SAMPLE_RATE + " Hz · starting"));
        }

        Spinner gain = new Spinner(this);
        String[] gains = {"+0 dB", "+3 dB", "+6 dB", "+9 dB", "+12 dB"};
        gain.setAdapter(new ArrayAdapter<>(this, android.R.layout.simple_spinner_dropdown_item, gains));
        gain.setSelection(Math.max(0, Math.min(4, outputGainDb / 3)));
        audioCard.addView(settingsControl("Output gain", gain));

        LinearLayout midiCard = settingsCard();
        content.addView(midiCard);
        midiCard.addView(settingsHeading("MIDI inputs"));
        MidiManager midiManager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        MidiDeviceInfo[] midiDevices = midiManager == null ? new MidiDeviceInfo[0] : midiManager.getDevices();
        Set<String> savedMidi = preferences.getStringSet("midi.inputs", null);
        Map<CheckBox, String> midiChecks = new LinkedHashMap<>();
        for (MidiDeviceInfo info : midiDevices) {
            String name = midiDeviceName(info);
            CheckBox check = new CheckBox(this);
            check.setText(name);
            check.setTextColor(0xFFE2F2F5);
            check.setChecked(savedMidi == null || savedMidi.contains(name));
            midiCard.addView(check);
            midiChecks.put(check, name);
        }
        if (midiDevices.length == 0) midiCard.addView(settingsValue("Status", "No MIDI devices connected"));

        Button test = button("Test C4");
        test.setEnabled(audioRunning);
        test.setOnClickListener(view -> playTestNote());
        midiCard.addView(test);

        LinearLayout httpCard = settingsCard();
        content.addView(httpCard);
        httpCard.addView(settingsHeading("HTTP server"));
        Switch http = new Switch(this);
        http.setText("Enable HTTP server");
        http.setTextColor(0xFFE2F2F5);
        http.setChecked(false);
        http.setEnabled(false);
        httpCard.addView(http);
        httpCard.addView(settingsValue("Status", "Disabled by default · Android integration pending"));

        AlertDialog dialog = new AlertDialog.Builder(this)
                .setView(scroll)
                .setNegativeButton("Discard", null)
                .setPositiveButton("Apply", (unused, which) -> {
                    AudioOutputChoice choice = audioOutputChoices.get(output.getSelectedItemPosition());
                    selectedAudioDeviceId = choice.id;
                    selectedAudioDeviceKey = choice.key;
                    latencyMode = latency.getSelectedItemPosition();
                    outputGainDb = gain.getSelectedItemPosition() * 3;
                    java.util.HashSet<String> enabledMidi = new java.util.HashSet<>();
                    for (Map.Entry<CheckBox, String> entry : midiChecks.entrySet()) {
                        if (entry.getKey().isChecked()) enabledMidi.add(entry.getValue());
                    }
                    preferences.edit()
                            .putString("audio.output", selectedAudioDeviceKey)
                            .putInt("audio.latency", latencyMode)
                            .putInt("audio.gain_db", outputGainDb)
                            .putStringSet("midi.inputs", enabledMidi)
                            .apply();
                    setNativeOutputGain(outputGainDb);
                    if (audioRunning) switchAudioOutput();
                    closeMidi();
                    if (audioRunning) openMidiInputs();
                    restoreVisiblePage();
                })
                .create();
        refreshDevices.setOnClickListener(view -> {
            refreshAudioOutputs();
            dialog.dismiss();
            showSettingsDialog();
            Toast.makeText(this, "Audio and MIDI devices refreshed", Toast.LENGTH_SHORT).show();
        });
        dialog.setOnShowListener(unused -> {
            Window window = dialog.getWindow();
            if (window != null) {
                window.setBackgroundDrawable(surface(0xFF0A1B24, 24, 0xFF2A4B57, 1));
                window.setDimAmount(0.72f);
                window.addFlags(android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND);
                window.setGravity(android.view.Gravity.BOTTOM);
                window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT,
                        (int) (getResources().getDisplayMetrics().heightPixels * 0.92f));
            }
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(0xFF5CE2F5);
            dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setTextColor(0xFF91A9B1);
        });
        dialog.show();
    }

    private LinearLayout settingsCard() {
        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setPadding(dp(16), dp(4), dp(16), dp(14));
        card.setBackground(surface(0xFF112B36, 16, 0xFF2A4B57, 1));
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        params.bottomMargin = dp(12);
        card.setLayoutParams(params);
        return card;
    }

    private TextView settingsHeading(String text) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextColor(0xFF5CE2F5);
        view.setTextSize(19);
        applyDisplayTypeface(view);
        view.setPadding(0, dp(16), 0, dp(8));
        return view;
    }

    private void applyDisplayTypeface(TextView view) {
        if (displayTypeface == null) {
            displayTypeface = android.graphics.Typeface.createFromAsset(
                    getAssets(), "fonts/ChakraPetch-SemiBold.ttf");
        }
        view.setTypeface(displayTypeface, android.graphics.Typeface.NORMAL);
    }

    private LinearLayout settingsValue(String label, String value) {
        TextView text = new TextView(this);
        text.setText(value);
        text.setTextColor(0xFFE2F2F5);
        return settingsControl(label, text);
    }

    private LinearLayout settingsControl(String label, View control) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(android.view.Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(6), 0, dp(6));
        TextView name = new TextView(this);
        name.setText(label);
        name.setTextColor(0xFF91A9B1);
        row.addView(name, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.42f));
        row.addView(control, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 0.58f));
        return row;
    }

    /** The buffer a mode runs, in samples: the latency follows from it. */
    private static String latencyLabel(int mode) {
        return switch (mode) {
            case 1 -> "256 samples";
            case 2 -> "512 samples";
            default -> "128 samples";
        };
    }

    private String activePluginDisplayName() {
        return activePluginName + (activePluginVersion.isBlank()
                ? "" : " " + versionLabel(activePluginVersion));
    }

    private static String versionLabel(String version) {
        if (version == null || version.isBlank()) return "";
        String clean = version.trim();
        if (clean.startsWith("v") || clean.startsWith("V")) clean = clean.substring(1);
        return "v" + clean;
    }

    private static String thermalLabel(int status) {
        return switch (status) {
            case PowerManager.THERMAL_STATUS_LIGHT -> "Light";
            case PowerManager.THERMAL_STATUS_MODERATE -> "Moderate";
            case PowerManager.THERMAL_STATUS_SEVERE -> "Severe · reduce workload";
            case PowerManager.THERMAL_STATUS_CRITICAL -> "Critical";
            case PowerManager.THERMAL_STATUS_EMERGENCY -> "Emergency";
            case PowerManager.THERMAL_STATUS_SHUTDOWN -> "Shutdown imminent";
            default -> "Nominal";
        };
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable surface(int color, int radiusDp, int strokeColor, int strokeDp) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setColor(color);
        drawable.setCornerRadius(dp(radiusDp));
        if (strokeDp > 0) drawable.setStroke(dp(strokeDp), strokeColor);
        return drawable;
    }

    private Button button(String text) {
        Button button = new Button(this);
        button.setText(text);
        button.setTextColor(0xFF07141A);
        button.setBackgroundTintList(android.content.res.ColorStateList.valueOf(0xFF5CE2F5));
        button.setAllCaps(false);
        return button;
    }

    private void startEngine() {
        if (engineStarting || audioRunning) return;
        engineStarting = true;
        StartupTimeline startup = new StartupTimeline("android");
        Thread loader = new Thread(() -> {
            try {
                File store = pluginStoreRoot();
                File data = pluginDataRoot();
                File legacyAddons = new File(data, "addons");
                if (!store.mkdirs() && !store.isDirectory()) throw new IllegalStateException("Cannot create plugin store");
                // Android's scoped external storage may report EACCES instead of ENOENT
                // when the core probes this legacy migration directory.
                if (!legacyAddons.mkdirs() && !legacyAddons.isDirectory()) {
                    throw new IllegalStateException("Cannot create legacy plugin migration directory");
                }
                // Package discovery must complete before startup selection. Running these jobs
                // from a separate main-thread callback raced the engine on fresh installations:
                // Core observed an empty catalog while the bundled piano was still being copied.
                processInstallInbox();
                ensureBundledPlugins();
                List<String> candidates = startupPluginRoots(store);
                Throwable activationError = null;
                boolean activated = false;
                for (String root : candidates) {
                    try {
                        if (!activateInstalledPlugin(root, store.getAbsolutePath(), data.getAbsolutePath())) {
                            throw new IllegalStateException("The installed plugin could not be activated");
                        }
                        activated = true;
                        break;
                    } catch (Throwable candidateError) {
                        activationError = candidateError;
                        Log.w("RackForge", "Installed plugin is unavailable: " + root, candidateError);
                    }
                }
                if (!activated) {
                    preferences.edit().remove("plugin.active_root").apply();
                    try {
                        ensureBundledControllers(controllerStoreRoot());
                    } catch (Throwable error) {
                        Log.w("RackForge", "Bundled controller install failed", error);
                    }
                    if (!keyLabSyncPlugins(store.getAbsolutePath())) {
                        Log.w("RackForge", "The controller plugin catalog could not be synchronized");
                    }
                    String failureDetail = activationError == null
                            ? "Select another installed plugin."
                            : activationError.getMessage() == null
                                    ? activationError.toString()
                                    : activationError.getMessage();
                    runOnUiThread(() -> {
                        finishPluginTransition();
                        activePluginName = "No plugin";
                        activePluginVersion = "";
                        pluginPackageRoot = null;
                        pluginWebEntry = null;
                        if (activePluginLabel != null) activePluginLabel.setText(activePluginDisplayName());
                        showEngineState(candidates.isEmpty() ? "No plugins installed" : "No plugin could start",
                                candidates.isEmpty()
                                        ? "Install a portable .rfplugin package to begin."
                                        : failureDetail);
                    });
                    return;
                }
                refreshActivePluginMetadata();
                restoreActivePluginResources();
                restorePersistedPluginSound();
                restorePersistedPlayChain();
                preferences.edit().putString(
                        "plugin.active_root", pluginPackageRoot.getAbsolutePath()).apply();
                startAudio();
                startup.advance(StartupPhaseOrder.AUDIO_READY);

                // Controller packages, LIVE metadata and LITTLE deliberately
                // follow the first working audio stream. None of this work is
                // allowed to postpone Touch Controller or audio availability.
                try {
                    ensureBundledControllers(controllerStoreRoot());
                } catch (Throwable error) {
                    Log.w("RackForge", "Bundled controller install failed", error);
                }
                try {
                    ensurePerformanceLibrary(pluginDataRoot().getAbsolutePath());
                } catch (Throwable error) {
                    Log.w("RackForge", "Performance library init failed", error);
                }
                if (!keyLabSyncPlugins(store.getAbsolutePath())) {
                    // A controller failure must never revoke a working audio
                    // stream. Hot-plug/reconnect can recover this layer later.
                    Log.w("RackForge", "The controller plugin catalog could not be synchronized");
                }
                openMidiInputs();
                startup.advance(StartupPhaseOrder.CONTROL_READY);
                startup.advance(StartupPhaseOrder.BACKGROUND_READY);
                runOnUiThread(() -> {
                    finishPluginTransition();
                    if (activePluginLabel != null) activePluginLabel.setText(activePluginDisplayName());
                    restoreVisiblePage();
                    Toast.makeText(this, activePluginName + " ready · 48 kHz", Toast.LENGTH_SHORT).show();
                });
            } catch (Throwable error) {
                Log.e("RackForge", "Plugin engine initialization failed", error);
                runOnUiThread(() -> {
                    finishPluginTransition();
                    showEngineState("Plugin could not start",
                            error.getMessage() == null ? "Unknown engine error" : error.getMessage());
                    Toast.makeText(this, error.getMessage(), Toast.LENGTH_LONG).show();
                });
            }
        }, "rackforge-engine-loader");
        loader.start();
    }

    private void restoreActivePluginResources() throws Exception {
        JSONObject context = new JSONObject(pluginWebContext());
        String pluginId = context.getJSONObject("instance").getString("plugin_id");
        JSONArray resources = context.optJSONArray("resources");
        if (resources == null) return;
        for (int index = 0; index < resources.length(); index++) {
            JSONObject resource = resources.getJSONObject(index);
            if (!"file".equals(resource.optString("kind"))) continue;
            String resourceId = resource.getString("id");
            String activeEntry = preferences.getString(
                    "resource.active_entry." + pluginId + "." + resourceId, null);
            if (activeEntry == null) continue;
            File copy = privatePluginResourceFile(pluginId, resourceId);
            if (!copy.isFile()) continue;
            JSONArray importTargets = resource.optJSONArray("import_targets");
            if (importTargets != null && importTargets.length() > 0) {
                String imported = importPluginResourceArchive(
                        resourceId,
                        copy.getAbsolutePath(),
                        new File(pluginDataRoot(), "resources").getAbsolutePath());
                if (imported == null || imported.isBlank()) {
                    throw new IllegalStateException(
                            "Could not migrate installed resource archive " + resourceId);
                }
                JSONArray installedIds = new JSONObject(imported)
                        .getJSONArray("installed_resource_ids");
                rememberImportedResources(
                        pluginId,
                        preferences.getString(
                                "resource.active_grant." + pluginId + "." + resourceId,
                                "__legacy_archive__"),
                        installedIds);
                preferences.edit()
                        .remove("resource.active_grant." + pluginId + "." + resourceId)
                        .remove("resource.active_entry." + pluginId + "." + resourceId)
                        .apply();
                if (!copy.delete()) {
                    Log.w("RackForge", "Could not remove migrated resource archive " + copy);
                }
                continue;
            }
            if (loadPluginResource(resourceId, copy.getAbsolutePath()) == 0) {
                throw new IllegalStateException("Could not restore plugin resource " + resourceId);
            }
        }
    }

    private List<String> startupPluginRoots(File store) throws Exception {
        String preferred = preferences.getString("plugin.active_root", null);
        JSONObject catalog = new JSONObject(installedPlugins(store.getAbsolutePath()));
        JSONArray plugins = catalog.getJSONArray("plugins");
        List<StartupPluginOrder.Candidate> candidates = new ArrayList<>();
        for (int index = 0; index < plugins.length(); index++) {
            JSONObject plugin = plugins.getJSONObject(index);
            candidates.add(new StartupPluginOrder.Candidate(
                    plugin.optString("plugin_id", ""),
                    plugin.optString("package_root", ""),
                    plugin.optBoolean("compatible"),
                    plugin.optBoolean("active")));
        }
        return StartupPluginOrder.roots(candidates, preferred);
    }

    private void startAudio() {
        lastObservedAudioXruns = -1;
        lastObservedRenderQueueUnderruns = -1;
        lastObservedEngineLockMisses = -1;
        lastObservedRenderErrors = -1;
        lastObservedMidiDroppedEvents = -1;
        lastObservedMaximumCallbackUs = -1;
        try {
            // Before the links compile: a mapped control works from the
            // first note.
            loadControllerMaps(pluginDataRoot().getAbsolutePath(),
                    pluginStoreRoot().getAbsolutePath(), controllerStoreRoot());
        } catch (Throwable error) {
            Log.e("RackForge", "Could not load the controller maps", error);
        }
        syncParameterLinksToRuntime();
        if (!startNativeAudio(selectedAudioDeviceId, latencyMode)) {
            throw new IllegalStateException("Native low-latency audio rejected the selected output");
        }
        audioRunning = true;
        startAudioService();
    }

    private void stabilizeAudioBufferAfterXrun() {
        try {
            JSONObject status = new JSONObject(nativeAudioStatus());
            long xruns = status.optLong("xruns", -1);
            long renderQueueUnderruns = status.optLong("render_queue_underruns", -1);
            long engineLockMisses = status.optLong("engine_lock_misses", -1);
            long renderErrors = status.optLong("render_errors", -1);
            long midiDroppedEvents = status.optLong("midi_dropped_events", -1);
            double maximumCallbackUs = status.optDouble("maximum_callback_us", -1);
            double callbackBudgetUs = status.optDouble("callback_budget_us", -1);
            if (lastObservedAudioXruns < 0) {
                Log.i("RackForge", "Audio continuity baseline: buffer="
                        + status.optInt("buffer_size_frames", -1) + "/"
                        + status.optInt("buffer_capacity_frames", -1)
                        + " frames burst=" + status.optInt("frames_per_burst", -1)
                        + " callbackFrames="
                        + status.optInt("frames_per_data_callback", -1)
                        + " callbackBudgetUs=" + Math.round(callbackBudgetUs)
                        + " callbackLoadPercent="
                        + Math.round(status.optDouble("callback_load_percent", -1))
                        + " renderQueueFrames=" + status.optInt("render_queue_frames", -1)
                        + " renderThreadPriorityResult="
                        + status.optInt("render_thread_priority_result", -1)
                        + " sharingMode=" + status.optInt("sharing_mode", -1)
                        + " performanceMode=" + status.optInt("performance_mode", -1));
            }
            if (renderQueueUnderruns >= 0 && lastObservedRenderQueueUnderruns >= 0
                    && renderQueueUnderruns > lastObservedRenderQueueUnderruns) {
                Log.w("RackForge", "Audio continuity render queue underrun: delta="
                        + (renderQueueUnderruns - lastObservedRenderQueueUnderruns)
                        + " total=" + renderQueueUnderruns
                        + " missingFrames="
                        + status.optLong("render_queue_underrun_frames", -1));
            }
            if (xruns >= 0 && lastObservedAudioXruns >= 0 && xruns > lastObservedAudioXruns) {
                int grownBursts = 0;
                while (grownBursts < 3 && growNativeAudioBuffer()) grownBursts++;
                if (grownBursts > 0) {
                    Log.w("RackForge", "Audio continuity xrun: delta="
                            + (xruns - lastObservedAudioXruns) + " total=" + xruns
                            + "; increased buffer by " + grownBursts + " burst(s)");
                } else {
                    Log.w("RackForge", "Audio continuity xrun: delta="
                            + (xruns - lastObservedAudioXruns) + " total=" + xruns
                            + "; buffer cannot grow further");
                }
            }
            if (engineLockMisses >= 0 && lastObservedEngineLockMisses >= 0
                    && engineLockMisses > lastObservedEngineLockMisses) {
                Log.w("RackForge", "Audio continuity engine lock miss: delta="
                        + (engineLockMisses - lastObservedEngineLockMisses)
                        + " total=" + engineLockMisses);
            }
            if (renderErrors >= 0 && lastObservedRenderErrors >= 0
                    && renderErrors > lastObservedRenderErrors) {
                Log.w("RackForge", "Audio continuity render error: delta="
                        + (renderErrors - lastObservedRenderErrors)
                        + " total=" + renderErrors);
            }
            if (midiDroppedEvents >= 0 && lastObservedMidiDroppedEvents >= 0
                    && midiDroppedEvents > lastObservedMidiDroppedEvents) {
                Log.w("RackForge", "Audio continuity MIDI queue overflow: delta="
                        + (midiDroppedEvents - lastObservedMidiDroppedEvents)
                        + " total=" + midiDroppedEvents);
            }
            if (maximumCallbackUs > callbackBudgetUs && callbackBudgetUs > 0
                    && maximumCallbackUs > lastObservedMaximumCallbackUs) {
                Log.w("RackForge", "Audio continuity slow callback: maximumUs="
                        + Math.round(maximumCallbackUs) + " budgetUs="
                        + Math.round(callbackBudgetUs));
            }
            lastObservedAudioXruns = xruns;
            lastObservedRenderQueueUnderruns = renderQueueUnderruns;
            lastObservedEngineLockMisses = engineLockMisses;
            lastObservedRenderErrors = renderErrors;
            lastObservedMidiDroppedEvents = midiDroppedEvents;
            lastObservedMaximumCallbackUs = Math.max(
                    lastObservedMaximumCallbackUs, maximumCallbackUs);
        } catch (Throwable error) {
            Log.w("RackForge", "Could not inspect AAudio continuity", error);
        }
    }

    private void startAudioService() {
        Intent service = new Intent(this, AudioEngineService.class);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) startForegroundService(service);
        else startService(service);
    }

    private void recoverAudioStream(int errorCode) {
        if (audioRecoveryInProgress || engineStarting) return;
        audioRecoveryInProgress = true;
        audioRunning = false;
        new Thread(() -> {
            try {
                stopNativeAudio();
                if (!startNativeAudio(selectedAudioDeviceId, latencyMode)) {
                    throw new IllegalStateException("AAudio could not reopen after error " + errorCode);
                }
                audioRunning = true;
                runOnUiThread(() -> {
                    audioRecoveryInProgress = false;
                    Toast.makeText(this, "Audio stream reconnected", Toast.LENGTH_SHORT).show();
                    if ("live".equals(currentPage)) showLive();
                });
            } catch (Throwable error) {
                Log.e("RackForge", "AAudio recovery failed", error);
                runOnUiThread(() -> {
                    audioRecoveryInProgress = false;
                    Toast.makeText(this, "Audio disconnected · open Settings to retry", Toast.LENGTH_LONG).show();
                });
            }
        }, "rackforge-audio-recovery").start();
    }

    private void switchAudioOutput() {
        int deviceId = selectedAudioDeviceId;
        String label = selectedAudioOutputLabel();
        new Thread(() -> {
            try {
                if (!startNativeAudio(deviceId, latencyMode)) throw new IllegalStateException("Cannot open " + label);
                runOnUiThread(() -> Toast.makeText(this, "Audio output: " + label, Toast.LENGTH_SHORT).show());
            } catch (Throwable error) {
                Log.e("RackForge", "Audio output switch failed", error);
                runOnUiThread(() -> Toast.makeText(this, error.getMessage(), Toast.LENGTH_LONG).show());
            }
        }, "rackforge-audio-switch").start();
    }

    private void refreshAudioOutputs() {
        AudioManager manager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        int previous = selectedAudioDeviceId;
        audioOutputChoices.clear();
        audioOutputChoices.add(new AudioOutputChoice(0, "default", "System default"));
        AudioDeviceInfo[] outputs = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS);
        java.util.Arrays.sort(outputs, Comparator.comparingInt(AudioDeviceInfo::getId));
        for (AudioDeviceInfo output : outputs) {
            if (!output.isSink()) continue;
            String product = output.getProductName() == null ? "Audio device" : output.getProductName().toString();
            String key = output.getType() + "|" + product;
            audioOutputChoices.add(new AudioOutputChoice(output.getId(), key,
                    typeLabel(output.getType()) + " · " + product));
        }
        int selectedIndex = 0;
        for (int index = 0; index < audioOutputChoices.size(); index++) {
            AudioOutputChoice choice = audioOutputChoices.get(index);
            if (choice.key.equals(selectedAudioDeviceKey)
                    || ("default".equals(selectedAudioDeviceKey) && choice.id == previous)) {
                selectedIndex = index;
            }
        }
        boolean disappeared = previous != 0 && selectedIndex == 0;
        boolean reappeared = previous == 0 && selectedIndex != 0
                && !"default".equals(selectedAudioDeviceKey);
        selectedAudioDeviceId = audioOutputChoices.get(selectedIndex).id;
        refreshingAudioOutputs = true;
        ArrayAdapter<AudioOutputChoice> adapter = new ArrayAdapter<>(this,
                android.R.layout.simple_spinner_item, new ArrayList<>(audioOutputChoices));
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        audioOutputSpinner.setAdapter(adapter);
        audioOutputSpinner.setSelection(selectedIndex, false);
        refreshingAudioOutputs = false;
        if ((disappeared || reappeared) && audioRunning) switchAudioOutput();
    }

    private void registerAudioDeviceUpdates() {
        AudioManager manager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        audioDeviceCallback = new AudioDeviceCallback() {
            @Override public void onAudioDevicesAdded(AudioDeviceInfo[] addedDevices) {
                runOnUiThread(() -> {
                    refreshAudioOutputs();
                    if ("diagnostics".equals(currentPage)) renderDiagnostics();
                    else if ("live".equals(currentPage)) showLive();
                });
            }

            @Override public void onAudioDevicesRemoved(AudioDeviceInfo[] removedDevices) {
                runOnUiThread(() -> {
                    refreshAudioOutputs();
                    if ("diagnostics".equals(currentPage)) renderDiagnostics();
                    else if ("live".equals(currentPage)) showLive();
                });
            }
        };
        manager.registerAudioDeviceCallback(audioDeviceCallback, null);
    }

    private void registerMidiDeviceUpdates() {
        MidiManager manager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (manager == null) return;
        midiDeviceCallback = new MidiManager.DeviceCallback() {
            @Override public void onDeviceAdded(MidiDeviceInfo device) {
                if (isPlayableMidiDevice(device)) scheduleMidiReconnect();
            }

            @Override public void onDeviceRemoved(MidiDeviceInfo device) {
                if (!isPlayableMidiDevice(device)) return;
                if (closeMidiDevice(device.getId()) && audioRunning) {
                    releaseMidiNotes();
                    Log.i("RackForge", "MIDI device removed; sustain and active notes released");
                    Toast.makeText(MainActivity.this,
                            "MIDI disconnected · notes released", Toast.LENGTH_SHORT).show();
                }
                scheduleMidiReconnect();
            }
        };
        manager.registerDeviceCallback(midiDeviceCallback, mainHandler);
    }

    private void scheduleMidiReconnect() {
        mainHandler.removeCallbacks(midiReconnect);
        mainHandler.postDelayed(midiReconnect, 300);
    }

    private void registerThermalMonitoring() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return;
        thermalMonitor = new ThermalMonitor(this);
        thermalMonitor.start();
    }

    private static final class ThermalMonitor {
        private final MainActivity activity;
        private final PowerManager power;
        private final PowerManager.OnThermalStatusChangedListener listener;

        ThermalMonitor(MainActivity activity) {
            this.activity = activity;
            power = (PowerManager) activity.getSystemService(Context.POWER_SERVICE);
            listener = status -> {
                activity.thermalStatus = status;
                if ("live".equals(activity.currentPage)) activity.runOnUiThread(activity::showLive);
            };
        }

        void start() {
            activity.thermalStatus = power.getCurrentThermalStatus();
            power.addThermalStatusListener(listener);
        }

        void stop() {
            power.removeThermalStatusListener(listener);
        }
    }

    private String selectedAudioOutputLabel() {
        for (AudioOutputChoice choice : audioOutputChoices) {
            if (choice.id == selectedAudioDeviceId) return choice.label;
        }
        return "System default";
    }

    private static String typeLabel(int type) {
        return switch (type) {
            case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "Built-in speaker";
            case AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "Earpiece";
            case AudioDeviceInfo.TYPE_USB_DEVICE -> "USB audio";
            case AudioDeviceInfo.TYPE_USB_HEADSET -> "USB headset";
            case AudioDeviceInfo.TYPE_USB_ACCESSORY -> "USB accessory";
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> "Headphones";
            case AudioDeviceInfo.TYPE_WIRED_HEADSET -> "Wired headset";
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP -> "Bluetooth";
            default -> "Audio output";
        };
    }

    private static final class AudioOutputChoice {
        final int id;
        final String key;
        final String label;

        AudioOutputChoice(int id, String key, String label) {
            this.id = id;
            this.key = key;
            this.label = label;
        }

        @Override public String toString() { return label; }
    }

    private final class MidiStreamDecoder {
        private final boolean keyLabSurface;
        private final boolean forwardMidi;
        private final int generation;
        private final int sourceKey;
        private final MidiSourceIdentity source;
        private int runningStatus = -1;
        private int messageStatus = -1;
        private int expectedDataBytes;
        private int dataCount;
        private final byte[] messageData = new byte[2];
        private boolean inSysEx;
        // SysEx is dropped, except an Identity Reply: at most 17 bytes, read
        // whole and handed to the native side, which knows the packages.
        private final byte[] sysEx = new byte[20];
        private int sysExLength;

        MidiStreamDecoder(boolean keyLabSurface, boolean forwardMidi, int generation,
                int sourceKey, MidiSourceIdentity source) {
            this.keyLabSurface = keyLabSurface;
            this.forwardMidi = forwardMidi;
            this.generation = generation;
            this.sourceKey = sourceKey;
            this.source = source;
        }

        synchronized void accept(byte[] bytes, int offset, int count) {
            int end = Math.min(bytes.length, offset + count);
            for (int index = Math.max(0, offset); index < end; index++) {
                int value = bytes[index] & 0xFF;
                if (value >= 0xF8) {
                    // MIDI Start, Continue and Stop may be a controller's
                    // transport buttons; the native side takes them as its
                    // package says. Clock and Active Sensing are not read.
                    if (value >= 0xFA && value <= 0xFC && forwardMidi && audioRunning) {
                        sendMidiMessageFromSource(sourceKey, value, 0, 0, 1);
                    }
                    continue;
                }
                if ((value & 0x80) != 0) {
                    acceptStatus(value);
                } else {
                    acceptData((byte) value);
                }
            }
        }

        private void acceptStatus(int status) {
            if (status == 0xF0) {
                inSysEx = true;
                sysEx[0] = (byte) 0xF0;
                sysExLength = 1;
                resetMessage();
                runningStatus = -1;
                return;
            }
            if (status == 0xF7) {
                if (inSysEx && sysExLength > 0 && sysExLength < sysEx.length) {
                    sysEx[sysExLength++] = (byte) 0xF7;
                    acceptSysEx();
                }
                inSysEx = false;
                sysExLength = 0;
                resetMessage();
                runningStatus = -1;
                return;
            }
            // Any other status ends a SysEx message cut short.
            if (inSysEx) {
                inSysEx = false;
                sysExLength = 0;
            }
            if (inSysEx) return;
            if (status >= 0x80 && status <= 0xEF) {
                runningStatus = status;
                messageStatus = status;
                expectedDataBytes = channelDataLength(status);
                dataCount = 0;
            } else {
                runningStatus = -1;
                resetMessage();
            }
        }

        private void acceptSysEx() {
            boolean identityReply = sysExLength >= 15 && (sysEx[1] & 0xFF) == 0x7E
                    && (sysEx[3] & 0xFF) == 0x06 && (sysEx[4] & 0xFF) == 0x02;
            if (!identityReply || !forwardMidi || sourceKey <= 0) return;
            byte[] reply = java.util.Arrays.copyOf(sysEx, sysExLength);
            try {
                if (identifyMidiSource(sourceKey, reply)) {
                    // A package the name alone could not choose: its messages
                    // may go out now.
                    mainHandler.post(() -> sendControllerConnectPlan(sourceKey, generation));
                }
            } catch (Throwable error) {
                Log.w("RackForge", "Could not read an Identity Reply from " + source.name, error);
            }
        }

        private void acceptData(byte value) {
            if (inSysEx) {
                // Longer than any Identity Reply: not one, so not kept.
                if (sysExLength > 0 && sysExLength < sysEx.length - 1) {
                    sysEx[sysExLength++] = value;
                } else {
                    sysExLength = 0;
                }
                return;
            }
            if (messageStatus < 0) {
                if (runningStatus < 0) return;
                messageStatus = runningStatus;
                expectedDataBytes = channelDataLength(runningStatus);
                dataCount = 0;
            }
            if (dataCount < messageData.length) messageData[dataCount] = value;
            dataCount++;
            if (dataCount != expectedDataBytes) return;
            int data1 = messageData[0] & 0x7F;
            int data2 = expectedDataBytes > 1 ? messageData[1] & 0x7F : 0;
            if (forwardMidi) observeMidiLearn(source, messageStatus, data1, data2);
            boolean consumed = false;
            if (keyLabSurface && (messageStatus & 0xF0) == 0xB0) {
                String response = keyLabHandleMidi(messageStatus, data1, data2);
                if (response != null) {
                    try {
                        consumed = new JSONObject(response).optBoolean("consume", true);
                    } catch (Exception error) {
                        consumed = true;
                    }
                    handleKeyLabResponse(response, generation);
                    if (data1 >= 44 && data1 <= 47 && data2 == 127) {
                        scheduleKeyLabLongPress(generation);
                    }
                }
            }
            if (!consumed && forwardMidi && audioRunning) {
                sendMidiMessageFromSource(
                        sourceKey, messageStatus, data1, data2, expectedDataBytes + 1);
                // A pad is a note, a wheel a bend: any of them may be
                // mapped. A key that moves nothing leaves no touch to show.
                int kind = messageStatus & 0xF0;
                if (kind == 0xB0 || kind == 0x90 || kind == 0x80 || kind == 0xE0) {
                    scheduleParameterTouchHeader(generation);
                }
            }
            messageStatus = runningStatus;
            dataCount = 0;
        }

        private void resetMessage() {
            messageStatus = -1;
            expectedDataBytes = 0;
            dataCount = 0;
        }

        private static int channelDataLength(int status) {
            int command = status & 0xF0;
            return command == 0xC0 || command == 0xD0 ? 1 : 2;
        }
    }

    /**
     * After a control change reaches the engine, LITTLE's header names the
     * parameter its link moved -- the player's map, a learnt link or the
     * controller's defaults -- with its value. Asked once the render thread
     * has had a block to apply the link, and again a few times while nothing
     * has shown up, so a block that ran late does not lose the header; moves
     * in between share the asks.
     */
    private void scheduleParameterTouchHeader(int generation) {
        if (!parameterTouchScheduled.compareAndSet(false, true)) return;
        askParameterTouchHeader(generation, PARAMETER_TOUCH_HEADER_ATTEMPTS);
    }

    private void askParameterTouchHeader(int generation, int attemptsLeft) {
        mainHandler.postDelayed(() -> {
            if (generation != midiGeneration) {
                parameterTouchScheduled.set(false);
                return;
            }
            String response = keyLabParameterTouch();
            if (response != null) {
                parameterTouchScheduled.set(false);
                handleKeyLabResponse(response, generation);
            } else if (attemptsLeft > 1) {
                askParameterTouchHeader(generation, attemptsLeft - 1);
            } else {
                parameterTouchScheduled.set(false);
            }
        }, PARAMETER_TOUCH_HEADER_DELAY_MS);
    }

    private void handleKeyLabResponse(String json, int generation) {
        try {
            JSONObject response = new JSONObject(json);
            sendControllerPlanToKeyLab(response.getJSONArray("plan").toString(), generation);
            JSONObject command = response.optJSONObject("command");
            if (command != null) handleKeyLabCommand(command);
            long restoreAfterMs = response.optLong("restore_header_after_ms", 0);
            int headerGeneration = keyLabHeaderGeneration.incrementAndGet();
            if (restoreAfterMs > 0) {
                mainHandler.postDelayed(() -> {
                    if (generation != midiGeneration
                            || headerGeneration != keyLabHeaderGeneration.get()) return;
                    refreshKeyLabDisplay();
                }, restoreAfterMs);
            }
        } catch (Exception error) {
            Log.e("RackForge", "Invalid KeyLab controller response", error);
        }
    }

    private void scheduleKeyLabLongPress(int generation) {
        mainHandler.postDelayed(() -> {
            if (generation != midiGeneration) return;
            String response = keyLabPollLongPress();
            if (response != null) handleKeyLabResponse(response, generation);
        }, 710);
    }

    private void handleKeyLabCommand(JSONObject command) {
        String type = command.optString("type");
        switch (type) {
            case "set_mode" -> mainHandler.post(() -> showControllerMode(command.optString("mode")));
            case "select_plugin" -> mainHandler.post(() -> activatePlugin(
                    command.optString("root"), command.optString("name"),
                    command.optString("version")));
            case "activate_live" -> {
                JSONObject location = command.optJSONObject("location");
                if (location != null) activateLiveTarget(null, location);
            }
            case "preview_rack" -> {
                JSONObject rack = command.optJSONObject("rack");
                if (rack != null) previewRack(null, rack);
            }
            case "select_sound" -> selectControllerSound(command.optString("sound_id"));
            case "return_mode" -> {
                String soundId = command.optString("sound_id");
                if (!soundId.isBlank()) selectControllerSound(soundId);
                mainHandler.post(() -> showControllerMode(command.optString("mode")));
            }
            case "force_home" -> mainHandler.post(this::emergencyControllerHome);
            case "play_chain_add", "play_chain_enabled", "play_chain_remove" ->
                    editControllerPlayChain(type, command);
            default -> Log.d("RackForge", "Unsupported KeyLab menu command " + type);
        }
    }

    private void showControllerMode(String mode) {
        if ("live".equals(mode)) {
            currentPage = "live";
            showLive();
        } else if ("play".equals(mode)) {
            currentPage = "play";
            showPlay();
        }
    }

    private void emergencyControllerHome() {
        releaseMidiNotes();
        audioRunning = false;
        stopNativeAudio();
        stopService(new Intent(this, AudioEngineService.class));
        currentPage = "idle";
        showIdle();
        Toast.makeText(this, "Emergency HOME · plugin stopped", Toast.LENGTH_SHORT).show();
    }

    private void selectControllerSound(String soundId) {
        selectControllerSound(soundId, null);
    }

    /**
     * Selects the instrument's program. `envelope` is the shared command that
     * asked, when one did: it is confirmed once the program is in, or answered
     * with the error, so the surface that sent it is not left waiting.
     */
    private void selectControllerSound(String soundId, JSONObject envelope) {
        if (soundId == null || soundId.isBlank()) {
            if (envelope != null) {
                emitSharedSessionError(new IllegalArgumentException("No program was named."));
            }
            return;
        }
        new Thread(() -> {
            try {
                applyPluginSound(soundId);
                runOnUiThread(() -> {
                    publishSelectedPluginSound();
                    if (envelope != null) runConfirmedSharedCommand(envelope, () -> { });
                });
            } catch (Throwable error) {
                Log.w("RackForge", "Could not select sound " + soundId, error);
                if (envelope != null) emitSharedSessionError(error);
            }
        }, "rackforge-keylab-sound").start();
    }

    private void selectNativePluginSound(String requestId, JSONObject params) {
        String instanceId = params.optString("instance_id", "");
        String soundId = params.optString("sound_id", "");
        if (!"android-main".equals(instanceId) || soundId.isBlank()) {
            respondNativeHost(requestId, false, 400,
                    "The program target is not available in this Android session.", null);
            return;
        }
        new Thread(() -> {
            try {
                applyPluginSound(soundId);
                JSONObject result = new JSONObject().put("sound_id", soundId);
                runOnUiThread(() -> {
                    publishSelectedPluginSound();
                    respondNativeHost(requestId, true, 200, null, result);
                });
            } catch (Throwable error) {
                Log.e("RackForge", "Shared UI could not select sound " + soundId, error);
                respondNativeHost(requestId, false, 409,
                        error.getMessage() == null ? error.toString() : error.getMessage(), null);
            }
        }, "rackforge-shared-ui-sound").start();
    }

    private void applyPluginSound(String soundId) {
        if (!selectPluginSound(soundId)) {
            throw new IllegalStateException("The plugin rejected program " + soundId);
        }
        rememberActivePluginSound();
        if (keyLabSyncActivePlugin()) {
            refreshKeyLabDisplay();
        } else {
            // The Core selection is authoritative. A disconnected controller must not
            // prevent the shared UI from observing a successful program change.
            Log.w("RackForge", "KeyLab could not confirm sound " + soundId);
        }
    }

    private void publishSelectedPluginSound() {
        // Retain the legacy direct surface and also update the shared Web shell.
        sendPluginMessage(pluginWebContext());
        emitSessionSnapshot();
    }

    private void playTestNote() {
        sendMidiMessage(0x90, 60, 100, 3);
        webView.postDelayed(() -> sendMidiMessage(0x80, 60, 0, 3), 400);
    }

    private void openMidiInputs() {
        MidiManager manager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (manager == null) return;
        // LITTLE opens on the mode the app is in, so it hears the mode before
        // the KeyLab is taken.
        syncControllerActiveMode("live".equals(currentPage) ? "live"
                : "idle".equals(currentPage) ? "idle" : "play", false);
        int generation = midiGeneration;
        Set<String> enabledInputs = preferences.getStringSet("midi.inputs", null);
        for (MidiDeviceInfo info : manager.getDevices()) {
            if (!isPlayableMidiDevice(info)) continue;
            synchronized (midiDevicesById) {
                // Already open, or being opened: it keeps playing as it is.
                if (midiDevicesById.containsKey(info.getId())) continue;
            }
            String deviceName = midiDeviceName(info);
            boolean performanceEnabled = enabledInputs == null || enabledInputs.contains(deviceName);
            boolean keyLab = isKeyLabDevice(info, manager);
            // A RackForge controller is a control-plane device even when the user
            // has disabled it as a musical input. LITTLE must still be acquired.
            if (!performanceEnabled && !keyLab) continue;
            OpenMidiDevice record = new OpenMidiDevice(info);
            synchronized (midiDevicesById) { midiDevicesById.put(info.getId(), record); }
            manager.openDevice(info, device -> {
                if (device == null) {
                    // Not opened: the next look at the devices tries again.
                    synchronized (midiDevicesById) { midiDevicesById.remove(info.getId(), record); }
                    return;
                }
                synchronized (midiDevicesById) {
                    if (record.closed || !audioRunning || generation != midiGeneration) {
                        try { device.close(); } catch (Exception ignored) { }
                        return;
                    }
                    record.device = device;
                }
                synchronized (openMidiDevices) { openMidiDevices.add(device); }
                if (keyLab) openKeyLabDestinations(record, generation);
                List<Integer> deviceSources = new ArrayList<>();
                for (MidiDeviceInfo.PortInfo portInfo : info.getPorts()) {
                    if (portInfo.getType() != MidiDeviceInfo.PortInfo.TYPE_OUTPUT) continue;
                    boolean keyLabPrimary = keyLab && isPrimaryKeyLabPort(portInfo);
                    boolean forwardMidi = performanceEnabled && (!keyLab || keyLabPrimary);
                    MidiOutputPort port = device.openOutputPort(portInfo.getPortNumber());
                    if (port == null) continue;
                    synchronized (midiDevicesById) {
                        if (record.closed || !audioRunning || generation != midiGeneration) {
                            try { port.close(); } catch (Exception ignored) { }
                            continue;
                        }
                        record.outputs.add(port);
                    }
                    if (keyLab) {
                        Log.i("RackForge", "KeyLab source port " + portInfo.getPortNumber()
                                + " " + portInfo.getName() + " primary=" + keyLabPrimary);
                    }
                    MidiSourceIdentity source = midiSourceIdentity(info, portInfo);
                    final int sourceKey;
                    if (forwardMidi) {
                        try {
                            sourceKey = registerMidiSource(
                                    source.id,
                                    source.name,
                                    registeredMidiSources.getAndIncrement() == 0,
                                    keyLabPrimary
                                            ? "org.rackforge.arturia-keylab-essential-mk3"
                                            : "");
                        } catch (Throwable error) {
                            Log.e("RackForge", "Could not register MIDI source " + source.name, error);
                            try { port.close(); } catch (Exception ignored) { }
                            continue;
                        }
                    } else {
                        sourceKey = 0;
                    }
                    port.connect(new MidiReceiver() {
                        private final MidiStreamDecoder decoder = new MidiStreamDecoder(
                                keyLabPrimary, forwardMidi, generation, sourceKey, source);

                        @Override
                        public void onSend(byte[] data, int offset, int count, long timestamp) {
                            decoder.accept(data, offset, count);
                        }
                    });
                    synchronized (openMidiPorts) { openMidiPorts.add(port); }
                    if (sourceKey > 0) deviceSources.add(sourceKey);
                }
                synchronized (midiDevicesById) { record.sourceKeys.addAll(deviceSources); }
                // The KeyLab's in-process driver talks to it; any other
                // device is asked which model it is, and hears its package's
                // messages once the player allows them.
                if (!keyLab && !deviceSources.isEmpty()) {
                    synchronized (controllerDevices) {
                        for (int sourceKey : deviceSources) controllerDevices.put(sourceKey, record);
                    }
                    openControllerDestination(record, generation, deviceSources);
                }
            }, null);
        }
    }

    /**
     * A device Android offers as MIDI plays, whatever carries it: USB,
     * Bluetooth or another app's virtual device, as every port does on the
     * other hosts.
     */
    private static boolean isPlayableMidiDevice(MidiDeviceInfo info) {
        int type = info.getType();
        return type == MidiDeviceInfo.TYPE_USB || type == MidiDeviceInfo.TYPE_BLUETOOTH
                || type == MidiDeviceInfo.TYPE_VIRTUAL;
    }

    /** One device RackForge opened, with every port it opened on it. */
    private static final class OpenMidiDevice {
        final MidiDeviceInfo info;
        /** Set once Android hands the device over. */
        MidiDevice device;
        /** Set when the device is let go: a late open closes what it gets. */
        boolean closed;
        final List<MidiOutputPort> outputs = new ArrayList<>();
        /** Its MIDI ins by port number: a port opens once, whoever asks. */
        final Map<Integer, MidiInputPort> inputs = new LinkedHashMap<>();
        final List<Integer> sourceKeys = new ArrayList<>();

        OpenMidiDevice(MidiDeviceInfo info) {
            this.info = info;
        }
    }

    /** A MIDI in of an open device, opened once and shared. */
    private MidiInputPort openDeviceInput(OpenMidiDevice record, int portNumber) {
        synchronized (midiDevicesById) {
            if (record.closed || record.device == null) return null;
            MidiInputPort open = record.inputs.get(portNumber);
            if (open != null) return open;
            MidiInputPort port = record.device.openInputPort(portNumber);
            if (port == null) return null;
            record.inputs.put(portNumber, port);
            synchronized (openMidiDestinations) { openMidiDestinations.add(port); }
            return port;
        }
    }

    /** The devices no longer offered, closed: what a missed removal left. */
    private void closeVanishedMidiDevices() {
        MidiManager manager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (manager == null) return;
        Set<Integer> present = new java.util.HashSet<>();
        for (MidiDeviceInfo info : manager.getDevices()) present.add(info.getId());
        List<Integer> vanished = new ArrayList<>();
        synchronized (midiDevicesById) {
            for (int deviceId : midiDevicesById.keySet()) {
                if (!present.contains(deviceId)) vanished.add(deviceId);
            }
        }
        for (int deviceId : vanished) closeMidiDevice(deviceId);
    }

    /**
     * Closes one device and every port opened on it, and tells the native
     * side its sources went away; the other devices are not touched. Its
     * sources stay registered, so a replug plays and links as before.
     * Whether it was open.
     */
    private boolean closeMidiDevice(int deviceId) {
        OpenMidiDevice record;
        List<MidiOutputPort> outputs;
        List<MidiInputPort> inputs;
        List<Integer> sourceKeys;
        synchronized (midiDevicesById) {
            record = midiDevicesById.remove(deviceId);
            if (record == null) return false;
            record.closed = true;
            outputs = new ArrayList<>(record.outputs);
            inputs = new ArrayList<>(record.inputs.values());
            sourceKeys = new ArrayList<>(record.sourceKeys);
        }
        for (MidiOutputPort port : outputs) {
            synchronized (openMidiPorts) { openMidiPorts.remove(port); }
            try { port.close(); } catch (Exception ignored) { }
        }
        for (MidiInputPort port : inputs) {
            synchronized (openKeyLabDestinations) { openKeyLabDestinations.remove(port); }
            synchronized (openMidiDestinations) { openMidiDestinations.remove(port); }
            try { port.close(); } catch (Exception ignored) { }
        }
        for (int sourceKey : sourceKeys) {
            synchronized (openControllerDestinations) { openControllerDestinations.remove(sourceKey); }
            synchronized (openSetupDestinations) { openSetupDestinations.remove(sourceKey); }
            synchronized (controllerDevices) { controllerDevices.remove(sourceKey); }
            try {
                midiSourceDisconnected(sourceKey);
            } catch (Throwable error) {
                Log.w("RackForge", "Could not forget MIDI source " + sourceKey, error);
            }
        }
        if (record.device != null) {
            synchronized (openMidiDevices) { openMidiDevices.remove(record.device); }
            try { record.device.close(); } catch (Exception ignored) { }
        }
        Log.i("RackForge", "MIDI device closed: " + midiDeviceName(record.info)
                + " sources=" + sourceKeys);
        return true;
    }

    /** Universal Non-Realtime Identity Request, to every device on the cable. */
    private static final byte[] MIDI_IDENTITY_REQUEST = {
            (byte) 0xF0, 0x7E, 0x7F, 0x06, 0x01, (byte) 0xF7 };
    /** How long a device has to answer before its package's messages go out. */
    private static final long MIDI_IDENTITY_WINDOW_MS = 400;

    private void openControllerDestination(OpenMidiDevice record, int generation,
            List<Integer> sourceKeys) {
        MidiDeviceInfo info = record.info;
        // A device's first MIDI in is the one its own controls answer on.
        MidiDeviceInfo.PortInfo target = null;
        for (MidiDeviceInfo.PortInfo portInfo : info.getPorts()) {
            if (portInfo.getType() != MidiDeviceInfo.PortInfo.TYPE_INPUT) continue;
            if (target == null || portInfo.getPortNumber() < target.getPortNumber()) {
                target = portInfo;
            }
        }
        if (target == null) return;
        if (!audioRunning || generation != midiGeneration) return;
        MidiInputPort port = openDeviceInput(record, target.getPortNumber());
        if (port == null) {
            Log.w("RackForge", "Could not open the MIDI in of " + midiDeviceName(info));
            return;
        }
        synchronized (openControllerDestinations) {
            for (int sourceKey : sourceKeys) openControllerDestinations.put(sourceKey, port);
        }
        try {
            port.send(MIDI_IDENTITY_REQUEST, 0, MIDI_IDENTITY_REQUEST.length);
        } catch (Exception error) {
            Log.w("RackForge", "Could not ask " + midiDeviceName(info) + " which model it is",
                    error);
        }
        mainHandler.postDelayed(() -> {
            for (int sourceKey : sourceKeys) sendControllerConnectPlan(sourceKey, generation);
        }, MIDI_IDENTITY_WINDOW_MS);
    }

    /**
     * Sends a source's package messages to its device, once per connection:
     * the native side answers an empty plan when there are none, they are not
     * allowed, or they were sent.
     */
    private void sendControllerConnectPlan(int sourceKey, int generation) {
        if (generation != midiGeneration) return;
        MidiInputPort port;
        synchronized (openControllerDestinations) {
            port = openControllerDestinations.get(sourceKey);
        }
        if (port == null) return;
        String json;
        try {
            json = midiSourceConnectPlan(sourceKey);
        } catch (Throwable error) {
            Log.e("RackForge", "Could not read the controller's connect messages", error);
            return;
        }
        try {
            JSONArray plan = new JSONArray(json);
            long delayMs = 0;
            for (int index = 0; index < plan.length(); index++) {
                JSONObject step = plan.getJSONObject(index);
                JSONArray values = step.getJSONArray("bytes");
                byte[] message = new byte[values.length()];
                for (int byteIndex = 0; byteIndex < values.length(); byteIndex++) {
                    message[byteIndex] = (byte) values.getInt(byteIndex);
                }
                // A setup message goes to the port the package names for
                // it, such as the DAW port a controller changes mode on.
                MidiInputPort target = "setup".equals(step.optString("port", "input"))
                        ? setupDestination(sourceKey) : port;
                if (target == null) {
                    Log.w("RackForge", "No setup output for source " + sourceKey
                            + ": a setup message was not sent");
                    continue;
                }
                mainHandler.postDelayed(() -> {
                    if (generation != midiGeneration) return;
                    synchronized (openMidiDestinations) {
                        if (!openMidiDestinations.contains(target)) return;
                    }
                    try {
                        target.send(message, 0, message.length);
                    } catch (Exception error) {
                        Log.w("RackForge", "A controller connect message was not sent", error);
                    }
                }, delayMs);
                delayMs += step.optLong("settle_after_ms", 0);
            }
            if (plan.length() > 0) {
                Log.i("RackForge", "Controller connect messages scheduled for source "
                        + sourceKey + " steps=" + plan.length());
            }
        } catch (Exception error) {
            Log.e("RackForge", "Invalid controller connect plan", error);
        }
    }

    /**
     * The setup output of the controller on a source: among its device's MIDI
     * ins, named as its sources are, the one the package's setup_output
     * endpoint picks, the same choice the other hosts make. Opened once.
     */
    private MidiInputPort setupDestination(int sourceKey) {
        synchronized (openSetupDestinations) {
            MidiInputPort open = openSetupDestinations.get(sourceKey);
            if (open != null) return open;
        }
        OpenMidiDevice record;
        synchronized (controllerDevices) { record = controllerDevices.get(sourceKey); }
        if (record == null) return null;
        List<MidiDeviceInfo.PortInfo> inputs = new ArrayList<>();
        JSONArray names = new JSONArray();
        for (MidiDeviceInfo.PortInfo portInfo : record.info.getPorts()) {
            if (portInfo.getType() != MidiDeviceInfo.PortInfo.TYPE_INPUT) continue;
            inputs.add(portInfo);
            names.put(midiSourceIdentity(record.info, portInfo).name);
        }
        int index;
        try {
            index = midiSetupPort(sourceKey, names.toString());
        } catch (Throwable error) {
            Log.e("RackForge", "Could not choose the setup output", error);
            return null;
        }
        if (index < 0 || index >= inputs.size()) {
            Log.w("RackForge", "No single setup output among " + names);
            return null;
        }
        MidiInputPort port = openDeviceInput(record, inputs.get(index).getPortNumber());
        if (port == null) return null;
        synchronized (openSetupDestinations) { openSetupDestinations.put(sourceKey, port); }
        Log.i("RackForge", "Setup output for source " + sourceKey + ": "
                + names.optString(index));
        return port;
    }

    /** After the player allowed a package: what it sends goes out now. */
    private void sendControllerConnectPlans() {
        List<Integer> sourceKeys;
        synchronized (openControllerDestinations) {
            sourceKeys = new ArrayList<>(openControllerDestinations.keySet());
        }
        int generation = midiGeneration;
        for (int sourceKey : sourceKeys) sendControllerConnectPlan(sourceKey, generation);
    }

    private void openKeyLabDestinations(OpenMidiDevice record, int generation) {
        MidiDeviceInfo info = record.info;
        List<MidiDeviceInfo.PortInfo> inputs = new ArrayList<>();
        List<MidiDeviceInfo.PortInfo> namedMatches = new ArrayList<>();
        for (MidiDeviceInfo.PortInfo portInfo : info.getPorts()) {
            if (portInfo.getType() != MidiDeviceInfo.PortInfo.TYPE_INPUT) continue;
            inputs.add(portInfo);
            String name = portInfo.getName();
            if (name != null && !name.isBlank() && keyLabMatchesEndpointName(name)) {
                namedMatches.add(portInfo);
            }
        }
        if (inputs.isEmpty()) {
            Log.w("RackForge", "KeyLab detected without a MIDI destination port");
            return;
        }

        // Android often strips the USB MIDI jack names and publishes four anonymous
        // virtual cables for the KeyLab. In that case there is no API-level way to
        // distinguish MIDI from DINTHRU/MCU/HUI/ALV, so address every cable. Only the
        // controller's private control cable consumes RackForge SysEx messages.
        List<MidiDeviceInfo.PortInfo> targets = namedMatches.isEmpty() ? inputs : namedMatches;
        String acquirePlan = keyLabAcquirePlan();
        int opened = 0;
        for (MidiDeviceInfo.PortInfo target : targets) {
            if (!audioRunning || generation != midiGeneration) break;
            MidiInputPort port = openDeviceInput(record, target.getPortNumber());
            if (port == null) {
                Log.w("RackForge", "Could not open KeyLab destination port "
                        + target.getPortNumber());
                continue;
            }
            synchronized (openKeyLabDestinations) {
                openKeyLabDestinations.put(port, target.getPortNumber());
            }
            long initialDelayMs = opened * 750L;
            sendControllerPlan(port, target.getPortNumber(), acquirePlan, generation,
                    initialDelayMs);
            Log.i("RackForge", "KeyLab LITTLE destination port "
                    + target.getPortNumber() + " name=" + target.getName()
                    + " acquireDelayMs=" + initialDelayMs);
            opened++;
        }
        if (opened == 0) {
            Log.w("RackForge", "Could not open any KeyLab MIDI destination");
            return;
        }
        Log.i("RackForge", "KeyLab controller runtime acquired on Android using "
                + opened + " destination port(s)");
    }

    private void sendControllerPlan(MidiInputPort port, int destinationPort, String json,
            int generation, long initialDelayMs) {
        try {
            JSONArray plan = new JSONArray(json);
            long delayMs = initialDelayMs;
            for (int index = 0; index < plan.length(); index++) {
                JSONObject step = plan.getJSONObject(index);
                JSONArray values = step.getJSONArray("bytes");
                byte[] message = new byte[values.length()];
                for (int byteIndex = 0; byteIndex < values.length(); byteIndex++) {
                    message[byteIndex] = (byte) values.getInt(byteIndex);
                }
                long scheduledAt = delayMs;
                boolean lastStep = index == plan.length() - 1;
                mainHandler.postDelayed(() -> {
                    if (generation != midiGeneration) return;
                    synchronized (openMidiDestinations) {
                        if (!openMidiDestinations.contains(port)) return;
                    }
                    try {
                        port.send(message, 0, message.length);
                        if (lastStep) {
                            Log.i("RackForge", "KeyLab plan completed on destination port "
                                    + destinationPort);
                        }
                    } catch (Exception error) {
                        Log.e("RackForge", "KeyLab MIDI output failed on destination port "
                                + destinationPort, error);
                        // The native compositor advances optimistically when it hands a
                        // plan to Java. If the physical write fails, forget that delivered
                        // snapshot so the next refresh/reconnect is authoritative instead
                        // of sending a partial diff against a screen the controller never
                        // received.
                        keyLabInvalidateDisplay();
                    }
                }, scheduledAt);
                delayMs += step.optLong("settle_after_ms", 0);
            }
            Log.i("RackForge", "KeyLab plan scheduled on destination port "
                    + destinationPort + " steps=" + plan.length()
                    + " initialDelayMs=" + initialDelayMs);
        } catch (Exception error) {
            Log.e("RackForge", "Invalid KeyLab controller plan", error);
            keyLabInvalidateDisplay();
        }
    }

    private void sendControllerPlanToKeyLab(String plan, int generation) {
        synchronized (openKeyLabDestinations) {
            for (Map.Entry<MidiInputPort, Integer> destination
                    : openKeyLabDestinations.entrySet()) {
                sendControllerPlan(destination.getKey(), destination.getValue(), plan,
                        generation, 0);
            }
        }
    }

    private void refreshKeyLabDisplay() {
        String plan = keyLabRenderPlan();
        if (plan == null) return;
        sendControllerPlanToKeyLab(plan, midiGeneration);
    }

    private static void sendControllerPlanImmediately(MidiInputPort port, String json) {
        try {
            JSONArray plan = new JSONArray(json);
            for (int index = 0; index < plan.length(); index++) {
                JSONArray values = plan.getJSONObject(index).getJSONArray("bytes");
                byte[] message = new byte[values.length()];
                for (int byteIndex = 0; byteIndex < values.length(); byteIndex++) {
                    message[byteIndex] = (byte) values.getInt(byteIndex);
                }
                port.send(message, 0, message.length);
            }
        } catch (Exception error) {
            Log.w("RackForge", "KeyLab restore was incomplete", error);
        }
    }

    private boolean isKeyLabDevice(MidiDeviceInfo info, MidiManager midiManager) {
        Bundle properties = info.getProperties();
        String product = properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT, "");
        String name = properties.getString(MidiDeviceInfo.PROPERTY_NAME, "");
        if (keyLabMatchesProductName(product) || keyLabMatchesProductName(name)) return true;

        // A USB MIDI service names the USB device behind it: its vendor and
        // product ids answer for this device alone, whatever else is plugged.
        UsbDevice usb = midiUsbDevice(properties);
        if (usb != null) return keyLabMatchesUsbDevice(usb.getVendorId(), usb.getProductId());
        if (info.getType() != MidiDeviceInfo.TYPE_USB) return false;

        boolean physicalMatch = hasSupportedKeyLabUsbDevice();
        if (!physicalMatch) return false;
        if (keyLabMatchesEndpointName(product) || keyLabMatchesEndpointName(name)) return true;

        String manufacturer = properties.getString(MidiDeviceInfo.PROPERTY_MANUFACTURER, "");
        if (manufacturer.toLowerCase(Locale.ROOT).contains("arturia")) return true;

        // Some Android MIDI drivers publish no useful product/manufacturer text.
        // A single USB MIDI service alongside the declared VID/PID is unambiguous.
        int usbMidiDevices = 0;
        for (MidiDeviceInfo candidate : midiManager.getDevices()) {
            if (candidate.getType() == MidiDeviceInfo.TYPE_USB) usbMidiDevices++;
        }
        return usbMidiDevices == 1;
    }

    @SuppressWarnings("deprecation")
    private static UsbDevice midiUsbDevice(Bundle properties) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return properties.getParcelable(MidiDeviceInfo.PROPERTY_USB_DEVICE, UsbDevice.class);
        }
        Object usb = properties.getParcelable(MidiDeviceInfo.PROPERTY_USB_DEVICE);
        return usb instanceof UsbDevice device ? device : null;
    }

    private boolean hasSupportedKeyLabUsbDevice() {
        UsbManager manager = (UsbManager) getSystemService(Context.USB_SERVICE);
        if (manager == null) return false;
        for (UsbDevice device : manager.getDeviceList().values()) {
            if (keyLabMatchesUsbDevice(device.getVendorId(), device.getProductId())) return true;
        }
        return false;
    }

    private static boolean isPrimaryKeyLabPort(MidiDeviceInfo.PortInfo portInfo) {
        String name = portInfo.getName();
        String folded = name == null ? "" : name.toLowerCase(Locale.ROOT);
        if (folded.contains("mcu") || folded.contains("hui")
                || folded.contains("dinthru") || folded.contains("alv")) return false;
        return portInfo.getPortNumber() == 0;
    }

    private static String midiDeviceName(MidiDeviceInfo info) {
        Bundle properties = info.getProperties();
        String name = properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT);
        if (name == null || name.isBlank()) {
            name = properties.getString(MidiDeviceInfo.PROPERTY_NAME, "MIDI device");
        }
        return name;
    }

    private static MidiSourceIdentity midiSourceIdentity(
            MidiDeviceInfo info, MidiDeviceInfo.PortInfo port) {
        Bundle properties = info.getProperties();
        String manufacturer = properties.getString(MidiDeviceInfo.PROPERTY_MANUFACTURER, "");
        String product = properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT, "");
        String name = midiDeviceName(info);
        String serial = properties.getString(MidiDeviceInfo.PROPERTY_SERIAL_NUMBER, "");
        String portName = port.getName() == null ? "" : port.getName();
        String seed = manufacturer + "\u001f" + product + "\u001f" + name + "\u001f"
                + serial + "\u001f" + info.getType() + "\u001f" + port.getPortNumber()
                + "\u001f" + portName;
        String display = portName.isBlank() ? name : name + " · " + portName;
        return new MidiSourceIdentity("android.midi." + sha256Hex(seed), display);
    }

    private static String sha256Hex(String value) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256")
                    .digest(value.getBytes(StandardCharsets.UTF_8));
            StringBuilder hex = new StringBuilder(digest.length * 2);
            for (byte item : digest) hex.append(String.format(Locale.ROOT, "%02x", item & 0xff));
            return hex.toString();
        } catch (Exception error) {
            throw new IllegalStateException("SHA-256 is unavailable", error);
        }
    }

    private void observeMidiLearn(
            MidiSourceIdentity source, int status, int data1, int data2) {
        int kind = status & 0xF0;
        JSONObject message = new JSONObject();
        try {
            switch (kind) {
                case 0x80, 0x90 -> message.put("type", "note").put("note", data1);
                case 0xA0 -> message.put("type", "poly_pressure").put("note", data1);
                case 0xB0 -> message.put("type", "control_change").put("controller", data1);
                case 0xD0 -> message.put("type", "channel_pressure");
                case 0xE0 -> message.put("type", "pitch_bend");
                default -> { return; }
            }
            JSONObject candidate = new JSONObject()
                    .put("source", new JSONObject()
                            .put("id", source.id)
                            .put("name", source.name)
                            .put("primary", false))
                    .put("channel", (status & 0x0F) + 1)
                    .put("message", message);
            synchronized (midiLearnLock) {
                if (midiLearn != null && midiLearn.candidate == null) {
                    midiLearn.candidate = candidate;
                }
            }
        } catch (Exception error) {
            Log.e("RackForge", "Could not encode MIDI Learn candidate", error);
        }
    }

    private JSONArray midiSourceStatuses() throws Exception {
        LinkedHashMap<String, JSONObject> sources = new LinkedHashMap<>();
        Set<String> enabledInputs = preferences.getStringSet("midi.inputs", null);
        MidiManager manager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        if (manager != null) {
            for (MidiDeviceInfo info : manager.getDevices()) {
                if (!isPlayableMidiDevice(info)) continue;
                String deviceName = midiDeviceName(info);
                if (enabledInputs != null && !enabledInputs.contains(deviceName)) continue;
                boolean keyLab = isKeyLabDevice(info, manager);
                for (MidiDeviceInfo.PortInfo port : info.getPorts()) {
                    if (port.getType() != MidiDeviceInfo.PortInfo.TYPE_OUTPUT) continue;
                    if (keyLab && !isPrimaryKeyLabPort(port)) continue;
                    MidiSourceIdentity identity = midiSourceIdentity(info, port);
                    sources.put(identity.id, new JSONObject()
                            .put("source", new JSONObject()
                                    .put("id", identity.id)
                                    .put("name", identity.name)
                                    .put("primary", sources.isEmpty()))
                            .put("connected", true));
                }
            }
        }
        JSONArray result = new JSONArray();
        for (JSONObject source : sources.values()) result.put(source);
        return result;
    }

    private void closeMidi() {
        synchronized (openKeyLabDestinations) {
            for (MidiInputPort port : openKeyLabDestinations.keySet()) {
                sendControllerPlanImmediately(port, keyLabRestorePlan());
            }
            openKeyLabDestinations.clear();
        }
        midiGeneration++;
        synchronized (openMidiPorts) {
            for (MidiOutputPort port : openMidiPorts) try { port.close(); } catch (Exception ignored) { }
            openMidiPorts.clear();
        }
        synchronized (openControllerDestinations) { openControllerDestinations.clear(); }
        synchronized (openSetupDestinations) { openSetupDestinations.clear(); }
        synchronized (controllerDevices) { controllerDevices.clear(); }
        synchronized (midiDevicesById) {
            for (OpenMidiDevice record : midiDevicesById.values()) record.closed = true;
            midiDevicesById.clear();
        }
        registeredMidiSources.set(0);
        synchronized (openMidiDestinations) {
            for (MidiInputPort port : openMidiDestinations) {
                try { port.close(); } catch (Exception ignored) { }
            }
            openMidiDestinations.clear();
        }
        synchronized (openMidiDevices) {
            for (MidiDevice device : openMidiDevices) try { device.close(); } catch (Exception ignored) { }
            openMidiDevices.clear();
        }
        resetMidiSources();
    }

    private void renderDiagnostics() {
        String html = "<!doctype html><html><head><meta name='viewport' content='width=device-width,initial-scale=1'>"
                + "<style>" + css() + "</style></head><body><main>"
                + "<div class='eyebrow'>RACKFORGE ANDROID</div>"
                + "<h1>USB host prototype</h1>"
                + "<p class='lead'>Connect the powered hub, MIDI controller and USB audio interface, then return to this screen.</p>"
                + featureCard()
                + pluginCard()
                + usbCard()
                + midiCard()
                + audioCard()
                + "<p class='foot'>Install and select a portable plugin, then play the connected USB MIDI controller.</p>"
                + "</main></body></html>";
        webView.loadDataWithBaseURL("https://rackforge.local/", html, "text/html", "UTF-8", null);
    }

    private String featureCard() {
        PackageManager packages = getPackageManager();
        return card("Android capabilities",
                row("USB host", supported(packages, PackageManager.FEATURE_USB_HOST))
                        + row("MIDI", supported(packages, PackageManager.FEATURE_MIDI))
                        + row("Low-latency audio", supported(packages, PackageManager.FEATURE_AUDIO_LOW_LATENCY))
                        + row("Professional audio", supported(packages, PackageManager.FEATURE_AUDIO_PRO)));
    }

    private String pluginCard() {
        try {
            JSONObject catalog = new JSONObject(installedPlugins(pluginStoreRoot().getAbsolutePath()));
            JSONArray plugins = catalog.getJSONArray("plugins");
            return card("Portable plugin",
                    row("Installed", Integer.toString(plugins.length()))
                            + row("Active", audioRunning ? activePluginDisplayName() : "None")
                            + "<div class='ok'>Plugins are installed independently from RackForge.</div>");
        } catch (Exception error) {
            return card("Portable plugin", "<div class='bad'>" + escape(error.toString()) + "</div>");
        }
    }

    private String usbCard() {
        UsbManager manager = (UsbManager) getSystemService(Context.USB_SERVICE);
        List<UsbDevice> devices = new ArrayList<>(manager.getDeviceList().values());
        devices.sort(Comparator.comparingInt(UsbDevice::getDeviceId));
        StringBuilder body = new StringBuilder();
        for (UsbDevice device : devices) {
            String name = device.getProductName();
            if (name == null || name.isBlank()) name = device.getDeviceName();
            body.append(device(name,
                    String.format(Locale.ROOT, "VID %04X · PID %04X · %d interface(s)",
                            device.getVendorId(), device.getProductId(), device.getInterfaceCount())));
        }
        if (devices.isEmpty()) body.append(empty("No USB devices detected"));
        return card("USB devices · " + devices.size(), body.toString());
    }

    private String midiCard() {
        MidiManager manager = (MidiManager) getSystemService(Context.MIDI_SERVICE);
        MidiDeviceInfo[] devices = manager == null ? new MidiDeviceInfo[0] : manager.getDevices();
        StringBuilder body = new StringBuilder();
        for (MidiDeviceInfo device : devices) {
            Bundle properties = device.getProperties();
            String name = properties.getString(MidiDeviceInfo.PROPERTY_PRODUCT);
            if (name == null) name = properties.getString(MidiDeviceInfo.PROPERTY_NAME, "MIDI device");
            body.append(device(name, device.getPorts().length + " port(s) · type " + device.getType()));
        }
        if (devices.length == 0) body.append(empty("No MIDI devices detected"));
        return card("MIDI devices · " + devices.length, body.toString());
    }

    private String audioCard() {
        AudioManager manager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        AudioDeviceInfo[] outputs = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS);
        StringBuilder body = new StringBuilder();
        int usbCount = 0;
        for (AudioDeviceInfo output : outputs) {
            boolean usb = output.getType() == AudioDeviceInfo.TYPE_USB_DEVICE
                    || output.getType() == AudioDeviceInfo.TYPE_USB_HEADSET
                    || output.getType() == AudioDeviceInfo.TYPE_USB_ACCESSORY;
            if (usb) usbCount++;
            String name = output.getProductName().toString();
            String rates = output.getSampleRates().length == 0
                    ? "system-selected rate"
                    : join(output.getSampleRates()) + " Hz";
            body.append(device((usb ? "USB · " : "") + name,
                    rates + " · " + channelSummary(output.getChannelCounts())));
        }
        if (outputs.length == 0) body.append(empty("No audio outputs detected"));
        return card("Audio outputs · " + outputs.length,
                row("USB audio outputs", Integer.toString(usbCount)) + body);
    }

    private static String supported(PackageManager packages, String feature) {
        return packages.hasSystemFeature(feature) ? "Supported" : "Not declared";
    }

    private static String card(String title, String body) {
        return "<section><h2>" + escape(title) + "</h2>" + body + "</section>";
    }

    private static String row(String label, String value) {
        return "<div class='row'><span>" + escape(label) + "</span><strong>" + escape(value) + "</strong></div>";
    }

    private static String device(String name, String detail) {
        return "<div class='device'><strong>" + escape(name) + "</strong><small>" + escape(detail) + "</small></div>";
    }

    private static String empty(String message) {
        return "<div class='empty'>" + escape(message) + "</div>";
    }

    private static String channelSummary(int[] channels) {
        return channels.length == 0 ? "system-selected channels" : join(channels) + " ch";
    }

    private static String join(int[] values) {
        StringBuilder text = new StringBuilder();
        for (int index = 0; index < values.length; index++) {
            if (index > 0) text.append(", ");
            text.append(values[index]);
        }
        return text.toString();
    }

    private static String escape(String value) {
        return value.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
                .replace("\"", "&quot;").replace("'", "&#39;");
    }

    private static String css() {
        return "*{box-sizing:border-box}body{margin:0;background:#050f16;color:#e2f2f5;font:15px system-ui,sans-serif}"
                + "main{max-width:760px;margin:auto;padding:28px 18px 52px}.eyebrow{color:#5ce2f5;font-size:12px;font-weight:800;letter-spacing:.18em}"
                + "h1{font-size:34px;margin:8px 0}.lead{color:#8ca6af;line-height:1.55;margin:0 0 22px}"
                + "section{background:#112631;border:1px solid #2a4b57;border-radius:16px;padding:18px;margin:12px 0}"
                + "h2{color:#5ce2f5;font-size:17px;margin:0 0 12px}.row{display:flex;justify-content:space-between;gap:14px;padding:9px 0;border-bottom:1px solid #203e49}"
                + ".row:last-child{border:0}.row span{color:#91a9b1}.device{padding:11px 0;border-bottom:1px solid #203e49}.device:last-child{border:0}"
                + ".device strong,.device small{display:block}.device small{color:#91a9b1;margin-top:5px}.hash{word-break:break-all;color:#91a9b1;font:12px monospace;line-height:1.5;margin-top:12px}"
                + ".ok{color:#64dcb5;margin-top:12px}.bad{color:#f27777}.empty{color:#708a93;padding:8px 0}.foot{color:#708a93;font-size:12px;line-height:1.5;margin-top:18px}";
    }
}
