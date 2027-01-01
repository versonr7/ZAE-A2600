package com.versonr7.a2600app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.util.Log;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.RelativeLayout;
import android.widget.GridLayout;
import android.widget.Space;
import android.widget.TextView;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;

public class A2600Activity extends Activity implements SurfaceHolder.Callback {
    private static final String TAG = "A2600";
    private static final int REQ_OPEN_ROM = 1001;
    private static final int MAX_ROM_SIZE = 65536;

    static {
        System.loadLibrary("a2600_app");
    }

    public static native void nativeOnCreate();
    public static native void nativeOnSurfaceCreated(Surface surface);
    public static native void nativeOnSurfaceChanged(int width, int height);
    public static native void nativeOnSurfaceDestroyed();
    public static native void nativeOnPause();
    public static native void nativeOnResume();
    public static native void nativeOnDestroy();
    public static native void nativeOnTouch(float x, float y, int action);
    public static native void nativeOnFrame();
    public static native void nativeOnRenderThreadExit();
    public static native void nativeOnJoystick(int up, int down, int left, int right, int fire);
    public static native void nativeOnJoystickP2(int up, int down, int left, int right, int fire);
    public static native void nativeOnReset();
    public static native void nativeOnSelect();
    public static native void nativeRomBegin();
    public static native void nativeRomWrite8(int offset, long packed, int count);
    public static native void nativeRomCommit(int len);
    public static native int nativeGetAppMode();
    public static native int nativeGetFpsOverlay();
    public static native void nativeSetAppMode(int mode);
    public static native int nativeConsumeImportRom();

    private SurfaceView surfaceView;
    private volatile boolean running = false;
    private volatile boolean surfaceValid = false;
    private volatile boolean twoPlayerMode = false;
    private Thread renderThread;
    private final Object threadLock = new Object();
    private final Object frameLock = new Object();
    private volatile boolean frameReady = false;
    private long lastFrameNs = 0L;
    private static final long MIN_FRAME_INTERVAL_NS = 16_500_000L; // Exact ~60 Hz NTSC pacing
    private Choreographer.FrameCallback frameCallback;
    private View p1ControlsGroup;
    private View p2ControlsGroup;
    private Button btnFireP1Ref;
    private Button btnFireP2Ref;
    private Button btnToggle2P;
    private boolean touchHiddenByPad = false;
    private View quickDrawer;
    private Button btnDrawerTouch;
    private boolean touchVisibleState = true;
    private int lastAppMode = -1;
    private View[] emulatorHudViews;
    private TextView fpsText;
    private int p1Up, p1Down, p1Left, p1Right, p1Fire;
    private int p2Up, p2Down, p2Left, p2Right, p2Fire;
    private int fpsFrames = 0;
    private long fpsLastNs = 0L;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i(TAG, "Activity onCreate");

        // 1. إعدادات النافذة الأساسية تأتي أولاً قبل أي شيء
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        getWindow().setFlags(
            WindowManager.LayoutParams.FLAG_FULLSCREEN,
            WindowManager.LayoutParams.FLAG_FULLSCREEN);

        // 2. بناء الواجهة والعناصر
        FrameLayout rootLayout = new FrameLayout(this);
        surfaceView = new SurfaceView(this);
        surfaceView.getHolder().addCallback(this);
        surfaceView.setOnTouchListener((v, e) -> {
            if (nativeGetAppMode() == 0) {
                nativeOnTouch(e.getX(), e.getY(), e.getActionMasked());
                return true;
            }
            return false;
        });
        rootLayout.addView(surfaceView, new FrameLayout.LayoutParams(
                               FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));
        rootLayout.addView(createControlsOverlay(), new FrameLayout.LayoutParams(
                               FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));

        // 3. تعيين الواجهة للنشاط
        setContentView(rootLayout);

        // 4. إخفاء أشرطة النظام بعد تعيين الواجهة
        getWindow().getDecorView().setSystemUiVisibility(
            View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
            | View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
            | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);

        nativeOnCreate();
    }

    private void startRenderThread() {
        synchronized (threadLock) {
            if (renderThread != null && renderThread.isAlive()) return;
            running = true;
            frameReady = false;
            lastFrameNs = 0L;
            fpsFrames = 0;
            fpsLastNs = 0L;
            renderThread = new Thread(null, this::renderLoop, "ZA-Render", 8 * 1024 * 1024);
            renderThread.start();
        }
        runOnUiThread(() -> {
            if (frameCallback == null) {
                frameCallback = new Choreographer.FrameCallback() {
                    @Override
                    public void doFrame(long frameTimeNanos) {
                        if (!running) return;
                        if (lastFrameNs == 0L || (frameTimeNanos - lastFrameNs) >= MIN_FRAME_INTERVAL_NS) {
                            lastFrameNs = frameTimeNanos;
                            synchronized (frameLock) {
                                frameReady = true;
                                frameLock.notifyAll();
                            }
                        }
                        Choreographer.getInstance().postFrameCallback(this);
                    }
                };
            }
            Choreographer.getInstance().removeFrameCallback(frameCallback);
            Choreographer.getInstance().postFrameCallback(frameCallback);
        });
    }

    private void stopRenderThread() {
        Thread t;
        synchronized (threadLock) {
            running = false;
            t = renderThread;
            renderThread = null;
        }
        synchronized (frameLock) {
            frameReady = true;
            frameLock.notifyAll();
        }
        runOnUiThread(() -> {
            if (frameCallback != null) {
                Choreographer.getInstance().removeFrameCallback(frameCallback);
            }
        });
        if (t != null) {
            try {
                t.join(2000);
            } catch (InterruptedException e) {
                Log.e(TAG, "join", e);
            }
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        nativeOnPause();
        stopRenderThread();
    }

    @Override
    protected void onResume() {
        super.onResume();
        nativeOnResume();
        if (surfaceValid && surfaceView != null) { // ✅ pause بدون هدم السطح → أعد البناء
            Surface s = surfaceView.getHolder().getSurface();
            if (s != null && s.isValid()) {
                nativeOnSurfaceCreated(s);
                startRenderThread();
            }
        }
    }

    @Override
    public void onBackPressed() {
        if (nativeGetAppMode() != 0) {
            nativeSetAppMode(0);
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        stopRenderThread();
        nativeOnDestroy();
    }

    private void onGamepadInputDetected() {
        if (!touchHiddenByPad) {
            touchHiddenByPad = true;
            setTouchControlsVisible(false);
        }
    }

    private void setTouchControlsVisible(boolean visible) {
        int vis = visible ? View.VISIBLE : View.GONE;
        if (p1ControlsGroup != null) p1ControlsGroup.setVisibility(vis);
        if (btnFireP1Ref != null) btnFireP1Ref.setVisibility(vis);
        if (p2ControlsGroup != null) p2ControlsGroup.setVisibility(visible && twoPlayerMode ? View.VISIBLE : View.GONE);
        if (btnFireP2Ref != null) btnFireP2Ref.setVisibility(visible && twoPlayerMode ? View.VISIBLE : View.GONE);
        touchVisibleState = visible;
        if (btnDrawerTouch != null) btnDrawerTouch.setText(visible ? "Touch: ON" : "Touch: OFF");
    }

    private void applyAppModeUi(int mode) {
        boolean playing = (mode != 0);
        int hudVis = playing ? View.VISIBLE : View.GONE;
        if (emulatorHudViews != null) {
            for (View v : emulatorHudViews) {
                if (v != null) v.setVisibility(hudVis);
            }
        }
        if (fpsText != null) {
            fpsText.setVisibility((playing && nativeGetFpsOverlay() != 0) ? View.VISIBLE : View.GONE);
        }
        if (!playing) {
            if (quickDrawer != null) quickDrawer.setVisibility(View.GONE);
            if (p1ControlsGroup != null) p1ControlsGroup.setVisibility(View.GONE);
            if (btnFireP1Ref != null) btnFireP1Ref.setVisibility(View.GONE);
            if (p2ControlsGroup != null) p2ControlsGroup.setVisibility(View.GONE);
            if (btnFireP2Ref != null) btnFireP2Ref.setVisibility(View.GONE);
        } else {
            setTouchControlsVisible(!touchHiddenByPad);
        }
    }

    private void applyControlsAlpha(float alpha) {
        if (p1ControlsGroup != null) p1ControlsGroup.setAlpha(alpha);
        if (btnFireP1Ref != null) btnFireP1Ref.setAlpha(alpha);
        if (p2ControlsGroup != null) p2ControlsGroup.setAlpha(alpha);
        if (btnFireP2Ref != null) btnFireP2Ref.setAlpha(alpha);
    }

    private void applyControlsScale(float scale) {
        View[] views = {p1ControlsGroup, btnFireP1Ref, p2ControlsGroup, btnFireP2Ref};
        for (View v : views) {
            if (v != null) {
                v.setScaleX(scale);
                v.setScaleY(scale);
            }
        }
    }

    private View createQuickDrawer() {
        ScrollView scroll = new ScrollView(this);
        scroll.setBackground(makePill(Color.argb(215, 14, 18, 28), Color.argb(110, 255, 255, 255), 1, 16));
        scroll.setPadding(dp(12), dp(12), dp(12), dp(12));

        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);

        TextView title = new TextView(this);
        title.setText("Quick Menu");
        title.setTextColor(Color.WHITE);
        title.setTextSize(13);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setPadding(0, 0, 0, dp(10));
        col.addView(title);

        btnDrawerTouch = createTopButton("Touch: ON");
        LinearLayout.LayoutParams btnLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(36));
        btnLp.setMargins(0, 0, 0, dp(10));
        btnDrawerTouch.setLayoutParams(btnLp);
        btnDrawerTouch.setOnClickListener(v -> {
            touchHiddenByPad = false;
            setTouchControlsVisible(!touchVisibleState);
        });
        col.addView(btnDrawerTouch);

        TextView opLabel = new TextView(this);
        opLabel.setText("Opacity: 100%");
        opLabel.setTextColor(Color.rgb(210, 220, 235));
        opLabel.setTextSize(11);
        col.addView(opLabel);

        SeekBar opBar = new SeekBar(this);
        opBar.setMax(80);
        opBar.setProgress(80);
        opBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar sb, int p, boolean fromUser) {
                int pct = 20 + p;
                opLabel.setText("Opacity: " + pct + "%");
                applyControlsAlpha(pct / 100f);
            }
            @Override public void onStartTrackingTouch(SeekBar sb) {}
            @Override public void onStopTrackingTouch(SeekBar sb) {}
        });
        col.addView(opBar);

        TextView scLabel = new TextView(this);
        scLabel.setText("Scale: 100%");
        scLabel.setTextColor(Color.rgb(210, 220, 235));
        scLabel.setTextSize(11);
        scLabel.setPadding(0, dp(8), 0, 0);
        col.addView(scLabel);

        SeekBar scBar = new SeekBar(this);
        scBar.setMax(60);
        scBar.setProgress(30);
        scBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar sb, int p, boolean fromUser) {
                int pct = 70 + p;
                scLabel.setText("Scale: " + pct + "%");
                applyControlsScale(pct / 100f);
            }
            @Override public void onStartTrackingTouch(SeekBar sb) {}
            @Override public void onStopTrackingTouch(SeekBar sb) {}
        });
        col.addView(scBar);

        Button btnBackMenu = createTopButton("Back to Menu");
        LinearLayout.LayoutParams menuLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(34));
        menuLp.setMargins(0, dp(12), 0, 0);
        btnBackMenu.setLayoutParams(menuLp);
        btnBackMenu.setOnClickListener(v -> {
            if (quickDrawer != null) quickDrawer.setVisibility(View.GONE);
            nativeSetAppMode(0);
        });
        col.addView(btnBackMenu);

        Button btnClose = createTopButton("Close");
        LinearLayout.LayoutParams closeLp = new LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(34));
        closeLp.setMargins(0, dp(12), 0, 0);
        btnClose.setLayoutParams(closeLp);
        btnClose.setOnClickListener(v -> {
            if (quickDrawer != null) quickDrawer.setVisibility(View.GONE);
        });
        col.addView(btnClose);

        scroll.addView(col);
        scroll.setVisibility(View.GONE);
        return scroll;
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        boolean down = (event.getAction() == KeyEvent.ACTION_DOWN);
        boolean up = (event.getAction() == KeyEvent.ACTION_UP);
        boolean firstDown = down && event.getRepeatCount() == 0;
        switch (code) {
        case KeyEvent.KEYCODE_DPAD_UP:
            if (down || up) {
                onGamepadInputDetected();
                p1Up = down ? 1 : 0;
                sendP1();
            }
            return true;
        case KeyEvent.KEYCODE_DPAD_DOWN:
            if (down || up) {
                onGamepadInputDetected();
                p1Down = down ? 1 : 0;
                sendP1();
            }
            return true;
        case KeyEvent.KEYCODE_DPAD_LEFT:
            if (down || up) {
                onGamepadInputDetected();
                p1Left = down ? 1 : 0;
                sendP1();
            }
            return true;
        case KeyEvent.KEYCODE_DPAD_RIGHT:
            if (down || up) {
                onGamepadInputDetected();
                p1Right = down ? 1 : 0;
                sendP1();
            }
            return true;
        case KeyEvent.KEYCODE_BUTTON_A: // Cross (X) -> FIRE
        case KeyEvent.KEYCODE_BUTTON_X: // Square -> FIRE
            if (down || up) {
                onGamepadInputDetected();
                p1Fire = down ? 1 : 0;
                sendP1();
            }
            return true;
        case KeyEvent.KEYCODE_BUTTON_Y: // Triangle -> Toggle 1P/2P
            if (firstDown) {
                onGamepadInputDetected();
                toggleTwoPlayerMode();
            }
            return true;
        case KeyEvent.KEYCODE_BUTTON_B: // Circle -> reserved (never stops movement)
            if (down || up) onGamepadInputDetected();
            return true;
        case KeyEvent.KEYCODE_BUTTON_SELECT: // SHARE -> Atari SELECT
            if (firstDown) {
                onGamepadInputDetected();
                nativeOnSelect();
            }
            return true;
        case KeyEvent.KEYCODE_BUTTON_START: // OPTIONS -> Atari RESET
            if (firstDown) {
                onGamepadInputDetected();
                nativeOnReset();
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if ((event.getSource() & android.view.InputDevice.SOURCE_JOYSTICK) == android.view.InputDevice.SOURCE_JOYSTICK) {
            float sx = event.getAxisValue(MotionEvent.AXIS_X);
            float sy = event.getAxisValue(MotionEvent.AXIS_Y);
            float hx = event.getAxisValue(MotionEvent.AXIS_HAT_X);
            float hy = event.getAxisValue(MotionEvent.AXIS_HAT_Y);
            float x = Math.abs(hx) > 0.2f ? hx : sx;
            float y = Math.abs(hy) > 0.2f ? hy : sy;
            int up = y < -0.4f ? 1 : 0;
            int down = y > 0.4f ? 1 : 0;
            int left = x < -0.4f ? 1 : 0;
            int right = x > 0.4f ? 1 : 0;
            if (up != 0 || down != 0 || left != 0 || right != 0) {
                onGamepadInputDetected();
            }
            if (up != p1Up || down != p1Down || left != p1Left || right != p1Right) {
                p1Up = up;
                p1Down = down;
                p1Left = left;
                p1Right = right;
                sendP1();
            }
            return true;
        }
        return super.onGenericMotionEvent(event);
    }

    private View createControlsOverlay() {
        RelativeLayout overlay = new RelativeLayout(this);

        // Player 1 Smooth Circular D-Pad
        View dpadLayout = createCircleDpad(false);
        p1ControlsGroup = dpadLayout;
        int dpadSize = dp(148);
        RelativeLayout.LayoutParams dpadParams = new RelativeLayout.LayoutParams(dpadSize, dpadSize);
        dpadParams.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        dpadParams.addRule(RelativeLayout.ALIGN_PARENT_LEFT);
        dpadParams.setMargins(dp(24), 0, 0, dp(24));
        dpadLayout.setLayoutParams(dpadParams);

        // Player 1 Circular Fire Button
        Button btnFire = createFireButton();
        btnFireP1Ref = btnFire;
        int fireSize = dp(78);
        RelativeLayout.LayoutParams fireParams = new RelativeLayout.LayoutParams(fireSize, fireSize);
        fireParams.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        fireParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        fireParams.setMargins(0, 0, dp(32), dp(42));
        btnFire.setLayoutParams(fireParams);

        // Player 2 Controls (shown only in 2P mode)
        View p2Dpad = createCircleDpad(true);
        RelativeLayout.LayoutParams p2DpadParams = new RelativeLayout.LayoutParams(dpadSize, dpadSize);
        p2DpadParams.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        p2DpadParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        p2DpadParams.setMargins(0, 0, dp(24), dp(24));
        p2Dpad.setLayoutParams(p2DpadParams);
        p2Dpad.setVisibility(View.GONE);
        p2ControlsGroup = p2Dpad;

        btnFireP2Ref = createFireButton();
        int fire2Size = dp(68);
        RelativeLayout.LayoutParams fire2Params = new RelativeLayout.LayoutParams(fire2Size, fire2Size);
        fire2Params.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        fire2Params.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        fire2Params.setMargins(0, 0, dp(184), dp(48));
        btnFireP2Ref.setLayoutParams(fire2Params);
        btnFireP2Ref.setVisibility(View.GONE);

        // Responsive Top HUD Buttons (dp-scaled, pill-shaped, never clipped)
        Button btnRom = createTopButton("ROM");
        btnRom.setId(View.generateViewId());
        RelativeLayout.LayoutParams romParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, dp(36));
        romParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        romParams.addRule(RelativeLayout.ALIGN_PARENT_LEFT);
        romParams.setMargins(dp(18), dp(16), 0, 0);
        btnRom.setLayoutParams(romParams);

        btnToggle2P = createTopButton("1P");
        btnToggle2P.setId(View.generateViewId());
        RelativeLayout.LayoutParams p2BtnParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, dp(36));
        p2BtnParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        p2BtnParams.addRule(RelativeLayout.RIGHT_OF, btnRom.getId());
        p2BtnParams.setMargins(dp(8), dp(16), 0, 0);
        btnToggle2P.setLayoutParams(p2BtnParams);

        Button btnReset = createTopButton("RST");
        btnReset.setId(View.generateViewId());
        RelativeLayout.LayoutParams resetParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, dp(36));
        resetParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        resetParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        resetParams.setMargins(0, dp(16), dp(18), 0);
        btnReset.setLayoutParams(resetParams);

        Button btnSelect = createTopButton("SEL");
        btnSelect.setId(View.generateViewId());
        RelativeLayout.LayoutParams selParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, dp(36));
        selParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        selParams.addRule(RelativeLayout.LEFT_OF, btnReset.getId());
        selParams.setMargins(0, dp(16), dp(8), 0);
        btnSelect.setLayoutParams(selParams);

        overlay.addView(dpadLayout);
        overlay.addView(btnFire);
        overlay.addView(p2Dpad);
        overlay.addView(btnFireP2Ref);
        overlay.addView(btnRom);
        overlay.addView(btnToggle2P);
        overlay.addView(btnReset);
        overlay.addView(btnSelect);

        Button btnMenu = createTopButton("≡");
        RelativeLayout.LayoutParams menuParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, dp(36));
        menuParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        menuParams.addRule(RelativeLayout.LEFT_OF, btnSelect.getId());
        menuParams.setMargins(0, dp(16), dp(8), 0);
        btnMenu.setLayoutParams(menuParams);
        btnMenu.setOnClickListener(v -> {
            if (quickDrawer != null) {
                boolean show = quickDrawer.getVisibility() != View.VISIBLE;
                quickDrawer.setVisibility(show ? View.VISIBLE : View.GONE);
            }
        });
        overlay.addView(btnMenu);

        quickDrawer = createQuickDrawer();
        RelativeLayout.LayoutParams drawerParams = new RelativeLayout.LayoutParams(
            dp(190), RelativeLayout.LayoutParams.WRAP_CONTENT);
        drawerParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        drawerParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        drawerParams.setMargins(0, dp(60), dp(18), dp(18));
        quickDrawer.setLayoutParams(drawerParams);
        overlay.addView(quickDrawer);

        fpsText = new TextView(this);
        fpsText.setText("-- FPS");
        fpsText.setTextColor(Color.rgb(120, 255, 160));
        fpsText.setTextSize(12);
        fpsText.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        fpsText.setClickable(false);
        fpsText.setFocusable(false);
        fpsText.setBackground(makePill(Color.argb(135, 10, 14, 22), Color.argb(90, 120, 255, 160), 1, 14));
        fpsText.setPadding(dp(10), dp(4), dp(10), dp(4));
        RelativeLayout.LayoutParams fpsParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, RelativeLayout.LayoutParams.WRAP_CONTENT);
        fpsParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        fpsParams.addRule(RelativeLayout.CENTER_HORIZONTAL);
        fpsParams.setMargins(0, dp(18), 0, 0);
        overlay.addView(fpsText, fpsParams);

        emulatorHudViews = new View[]{ btnRom, btnToggle2P, btnSelect, btnReset, btnMenu, fpsText };
        applyAppModeUi(0);

        btnFire.setOnTouchListener((v, e) -> handleFireTouch(e, btnFire, false));
        btnFireP2Ref.setOnTouchListener((v, e) -> handleFireTouch(e, btnFireP2Ref, true));

        btnReset.setOnTouchListener((v, e) -> { if (e.getAction() == MotionEvent.ACTION_DOWN) nativeOnReset(); return true; });
        btnSelect.setOnTouchListener((v, e) -> { if (e.getAction() == MotionEvent.ACTION_DOWN) nativeOnSelect(); return true; });
        btnRom.setOnTouchListener((v, e) -> { if (e.getAction() == MotionEvent.ACTION_DOWN) openRomPicker(); return true; });
        btnToggle2P.setOnTouchListener((v, e) -> {
            if (e.getAction() == MotionEvent.ACTION_DOWN) toggleTwoPlayerMode();
            return true;
        });
        return overlay;
    }

    private void toggleTwoPlayerMode() {
        twoPlayerMode = !twoPlayerMode;
        btnToggle2P.setText(twoPlayerMode ? "2P" : "1P");
        btnToggle2P.setBackground(twoPlayerMode
            ? makePill(Color.argb(200, 0, 122, 220), Color.argb(220, 120, 200, 255), 1, 18)
            : makePill(Color.argb(135, 15, 20, 30), Color.argb(110, 255, 255, 255), 1, 18));
        boolean showTouch = touchVisibleState;
        if (p2ControlsGroup != null) p2ControlsGroup.setVisibility(showTouch && twoPlayerMode ? View.VISIBLE : View.GONE);
        if (btnFireP2Ref != null) btnFireP2Ref.setVisibility(showTouch && twoPlayerMode ? View.VISIBLE : View.GONE);
        if (btnFireP1Ref != null) {
            int size = dp(twoPlayerMode ? 68 : 78);
            RelativeLayout.LayoutParams lp = new RelativeLayout.LayoutParams(size, size);
            lp.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
            if (twoPlayerMode) {
                lp.addRule(RelativeLayout.ALIGN_PARENT_LEFT);
                lp.setMargins(dp(184), 0, 0, dp(48));
            } else {
                lp.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
                lp.setMargins(0, 0, dp(32), dp(42));
                p2Up = 0; p2Down = 0; p2Left = 0; p2Right = 0; p2Fire = 0;
                sendP2();
            }
            btnFireP1Ref.setLayoutParams(lp);
        }
    }

    private void openRomPicker() {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType("*/*");
        startActivityForResult(intent, REQ_OPEN_ROM);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_OPEN_ROM && resultCode == RESULT_OK && data != null) {
            Uri uri = data.getData();
            if (uri == null) return;
            try (InputStream is = getContentResolver().openInputStream(uri);
                 ByteArrayOutputStream out = new ByteArrayOutputStream()) {
                if (is == null) return;
                byte[] buf = new byte[4096];
                int n;
                while ((n = is.read(buf)) != -1) {
                    if (out.size() + n > MAX_ROM_SIZE) {
                        Toast.makeText(this, "ROM too large (max 64 KB)", Toast.LENGTH_SHORT).show();
                        return;
                    }
                    out.write(buf, 0, n);
                }
                byte[] rom = out.toByteArray();
                if (rom.length == 0) return;

                nativeRomBegin();
                for (int i = 0; i < rom.length; i += 8) {
                    int cnt = Math.min(8, rom.length - i);
                    long packed = 0L;
                    for (int j = 0; j < cnt; j++) {
                        packed |= ((long) (rom[i + j] & 0xFF)) << (j * 8);
                    }
                    nativeRomWrite8(i, packed, cnt);
                }
                nativeRomCommit(rom.length);
                nativeSetAppMode(1);
                Toast.makeText(this, "Loaded ROM: " + rom.length + " bytes", Toast.LENGTH_SHORT).show();
                Log.i(TAG, "Imported ROM: " + rom.length + " bytes");
            } catch (Exception e) {
                Log.e(TAG, "ROM import failed", e);
                Toast.makeText(this, "Failed to load ROM", Toast.LENGTH_SHORT).show();
            }
        }
    }

    private Button createTransparentButton(String text) {
        Button btn = new Button(this);
        btn.setText(text);
        btn.setTextSize(24);
        btn.setBackgroundColor(Color.argb(100,0,0,0));
        btn.setTextColor(Color.WHITE);
        btn.setPadding(0,0,0,0);
        return btn;
    }

    private GridLayout.LayoutParams createGridParams(int row, int col) {
        GridLayout.LayoutParams params = new GridLayout.LayoutParams(GridLayout.spec(row), GridLayout.spec(col));
        params.width = 110;
        params.height = 110;
        return params;
    }

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable makeCircle(int fillColor, int strokeColor, int strokeDp) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(fillColor);
        d.setStroke(dp(strokeDp), strokeColor);
        return d;
    }

    private GradientDrawable makePill(int fillColor, int strokeColor, int strokeDp, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.RECTANGLE);
        d.setCornerRadius(dp(radiusDp));
        d.setColor(fillColor);
        d.setStroke(dp(strokeDp), strokeColor);
        return d;
    }

    private Button createTopButton(String text) {
        Button btn = new Button(this);
        btn.setText(text);
        btn.setAllCaps(false);
        btn.setSingleLine(true);
        btn.setTextSize(12);
        btn.setTypeface(Typeface.DEFAULT_BOLD);
        btn.setTextColor(Color.WHITE);
        btn.setMinWidth(0);
        btn.setMinimumWidth(0);
        btn.setMinHeight(0);
        btn.setMinimumHeight(0);
        btn.setPadding(dp(14), 0, dp(14), 0);
        btn.setBackground(makePill(Color.argb(135, 15, 20, 30), Color.argb(110, 255, 255, 255), 1, 18));
        return btn;
    }

    private Button createFireButton() {
        Button btn = new Button(this);
        btn.setText("FIRE");
        btn.setAllCaps(false);
        btn.setSingleLine(true);
        btn.setTextSize(13);
        btn.setTypeface(Typeface.DEFAULT_BOLD);
        btn.setTextColor(Color.WHITE);
        btn.setMinWidth(0);
        btn.setMinimumWidth(0);
        btn.setMinHeight(0);
        btn.setMinimumHeight(0);
        btn.setPadding(0, 0, 0, 0);
        btn.setGravity(Gravity.CENTER);
        btn.setBackground(makeCircle(Color.argb(135, 255, 86, 34), Color.argb(200, 255, 175, 120), 2));
        return btn;
    }

    private View createCircleDpad(boolean isP2) {
        FrameLayout ring = new FrameLayout(this);
        ring.setBackground(makeCircle(Color.argb(110, 14, 18, 28), Color.argb(120, 255, 255, 255), 2));

        String[] arrows = {"▲", "▼", "◀", "▶"};
        int[] gravities = {
            Gravity.TOP | Gravity.CENTER_HORIZONTAL,
            Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL,
            Gravity.LEFT | Gravity.CENTER_VERTICAL,
            Gravity.RIGHT | Gravity.CENTER_VERTICAL
        };
        for (int i = 0; i < 4; i++) {
            TextView tv = new TextView(this);
            tv.setText(arrows[i]);
            tv.setTextSize(16);
            tv.setTextColor(Color.argb(210, 255, 255, 255));
            tv.setClickable(false);
            tv.setFocusable(false);
            FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, gravities[i]);
            int m = dp(12);
            lp.setMargins(m, m, m, m);
            ring.addView(tv, lp);
        }

        View nub = new View(this);
        int nubSize = dp(42);
        nub.setBackground(makeCircle(Color.argb(150, 255, 255, 255), Color.argb(200, 255, 255, 255), 1));
        nub.setClickable(false);
        nub.setFocusable(false);
        FrameLayout.LayoutParams nubLp = new FrameLayout.LayoutParams(nubSize, nubSize, Gravity.CENTER);
        ring.addView(nub, nubLp);

        ring.setOnTouchListener((v, e) -> handleDpadZone(v, nub, e, isP2));
        return ring;
    }

    private void sendP1() {
        nativeOnJoystick(p1Up, p1Down, p1Left, p1Right, p1Fire);
    }

    private void sendP2() {
        nativeOnJoystickP2(p2Up, p2Down, p2Left, p2Right, p2Fire);
    }

    private boolean handleFireTouch(MotionEvent e, Button btn, boolean isP2) {
        int a = e.getActionMasked();
        boolean pressed = (a == MotionEvent.ACTION_DOWN || a == MotionEvent.ACTION_POINTER_DOWN || a == MotionEvent.ACTION_MOVE);
        if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) {
            pressed = false;
        }
        btn.setBackground(pressed
            ? makeCircle(Color.argb(220, 255, 100, 38), Color.argb(255, 255, 230, 170), 3)
            : makeCircle(Color.argb(135, 255, 86, 34), Color.argb(200, 255, 175, 120), 2));
        if (isP2) {
            p2Fire = pressed ? 1 : 0;
            sendP2();
        } else {
            p1Fire = pressed ? 1 : 0;
            sendP1();
        }
        return true;
    }

    private boolean handleDpadZone(View v, View nub, MotionEvent e, boolean isP2) {
        int a = e.getActionMasked();
        if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) {
            nub.setTranslationX(0f);
            nub.setTranslationY(0f);
            if (isP2) { p2Up = 0; p2Down = 0; p2Left = 0; p2Right = 0; sendP2(); }
            else { p1Up = 0; p1Down = 0; p1Left = 0; p1Right = 0; sendP1(); }
            return true;
        }
        float cx = v.getWidth() * 0.5f;
        float cy = v.getHeight() * 0.5f;
        float dx = e.getX() - cx;
        float dy = e.getY() - cy;
        float maxR = Math.min(cx, cy) * 0.58f;
        float dist = (float) Math.hypot(dx, dy);
        float tx = dist > maxR ? dx * (maxR / dist) : dx;
        float ty = dist > maxR ? dy * (maxR / dist) : dy;
        nub.setTranslationX(tx);
        nub.setTranslationY(ty);

        float dead = Math.min(cx, cy) * 0.22f;
        int up = dy < -dead ? 1 : 0;
        int down = dy > dead ? 1 : 0;
        int left = dx < -dead ? 1 : 0;
        int right = dx > dead ? 1 : 0;
        if (isP2) { p2Up = up; p2Down = down; p2Left = left; p2Right = right; sendP2(); }
        else { p1Up = up; p1Down = down; p1Left = left; p1Right = right; sendP1(); }
        return true;
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        stopRenderThread();
        surfaceValid = true;
        Surface s = holder.getSurface();
        if (android.os.Build.VERSION.SDK_INT >= 30 && s != null && s.isValid()) {
            s.setFrameRate(60.0f, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE);
        }
        nativeOnSurfaceCreated(s);
        startRenderThread();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        nativeOnSurfaceChanged(width, height);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        surfaceValid = false;
        stopRenderThread();
        nativeOnSurfaceDestroyed();
    }

    private void renderLoop() {
        while (running) {
            synchronized (frameLock) {
                while (running && !frameReady) {
                    try {
                        frameLock.wait(50);
                    } catch (InterruptedException e) {
                        break;
                    }
                }
                frameReady = false;
            }
            if (!running) break;
            nativeOnFrame();

            final int mode = nativeGetAppMode();
            if (mode != lastAppMode) {
                lastAppMode = mode;
                runOnUiThread(() -> applyAppModeUi(mode));
            }
            if (nativeConsumeImportRom() != 0) {
                runOnUiThread(this::openRomPicker);
            }

            fpsFrames++;
            long now = System.nanoTime();
            if (fpsLastNs == 0L) {
                fpsLastNs = now;
            } else if (now - fpsLastNs >= 500_000_000L) {
                final int fps = (int) Math.round(fpsFrames * 1_000_000_000.0 / (now - fpsLastNs));
                fpsFrames = 0;
                fpsLastNs = now;
                if (fpsText != null) {
                    runOnUiThread(() -> fpsText.setText(fps + " FPS"));
                }
            }
        }
        nativeOnRenderThreadExit();
    }
    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            getWindow().getDecorView().setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | View.SYSTEM_UI_FLAG_FULLSCREEN
                | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
        }
    }
}
