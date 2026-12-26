package com.versonr7.a2600app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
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
import android.graphics.Color;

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
    public static native void nativeOnReset();
    public static native void nativeRomBegin();
    public static native void nativeRomWrite8(int offset, long packed, int count);
    public static native void nativeRomCommit(int len);

    private SurfaceView surfaceView;
    private volatile boolean running = false;      // ✅
    private volatile boolean surfaceValid = false; // ✅
    private Thread renderThread;
    private final Object threadLock = new Object();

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
            renderThread = new Thread(null, this::renderLoop, "ZA-Render", 8 * 1024 * 1024);
            renderThread.start();
        }
    }

    private void stopRenderThread() {
        Thread t;
        synchronized (threadLock) {
            running = false;
            t = renderThread;
            renderThread = null;
        }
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
        if (surfaceValid) {                 // ✅ pause بدون هدم السطح → أعد البناء
            nativeOnSurfaceCreated(surfaceView.getHolder().getSurface());
            startRenderThread();
        }
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        stopRenderThread();
        nativeOnDestroy();
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        boolean down = (event.getAction() == KeyEvent.ACTION_DOWN);
        boolean up = (event.getAction() == KeyEvent.ACTION_UP);
        switch (code) {
        case KeyEvent.KEYCODE_DPAD_UP:
            if (down) nativeOnJoystick(1,0,0,0,0);
            else if (up) nativeOnJoystick(0,0,0,0,0);
            return true;
        case KeyEvent.KEYCODE_DPAD_DOWN:
            if (down) nativeOnJoystick(0,1,0,0,0);
            else if (up) nativeOnJoystick(0,0,0,0,0);
            return true;
        case KeyEvent.KEYCODE_DPAD_LEFT:
            if (down) nativeOnJoystick(0,0,1,0,0);
            else if (up) nativeOnJoystick(0,0,0,0,0);
            return true;
        case KeyEvent.KEYCODE_DPAD_RIGHT:
            if (down) nativeOnJoystick(0,0,0,1,0);
            else if (up) nativeOnJoystick(0,0,0,0,0);
            return true;
        case KeyEvent.KEYCODE_BUTTON_A:
        case KeyEvent.KEYCODE_BUTTON_X:
        case KeyEvent.KEYCODE_BUTTON_Y:
        case KeyEvent.KEYCODE_BUTTON_B:
            if (down) nativeOnJoystick(0,0,0,0,1);
            else if (up) nativeOnJoystick(0,0,0,0,0);
            return true;
        case KeyEvent.KEYCODE_BUTTON_START:
        case KeyEvent.KEYCODE_BUTTON_SELECT:
            if (down) nativeOnReset();
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if ((event.getSource() & android.view.InputDevice.SOURCE_JOYSTICK) == android.view.InputDevice.SOURCE_JOYSTICK) {
            float x = event.getAxisValue(MotionEvent.AXIS_X);
            float y = event.getAxisValue(MotionEvent.AXIS_Y);
            if (Math.abs(x) < 0.3f && Math.abs(y) < 0.3f) {
                nativeOnJoystick(0,0,0,0,0);
                return true;
            }
            nativeOnJoystick((y<-0.5f)?1:0,(y>0.5f)?1:0,(x<-0.5f)?1:0,(x>0.5f)?1:0,0);
            return true;
        }
        return super.onGenericMotionEvent(event);
    }

    private View createControlsOverlay() {
        RelativeLayout overlay = new RelativeLayout(this);
        Button btnUp = createTransparentButton("▲");
        Button btnDown = createTransparentButton("▼");
        Button btnLeft = createTransparentButton("◀");
        Button btnRight = createTransparentButton("▶");
        Button btnFire = createTransparentButton("🔥");
        Button btnReset = createTransparentButton("RST");
        Button btnRom = createTransparentButton("ROM");

        GridLayout dpadLayout = new GridLayout(this);
        dpadLayout.setColumnCount(3);
        dpadLayout.setRowCount(3);
        RelativeLayout.LayoutParams dpadParams = new RelativeLayout.LayoutParams(
            RelativeLayout.LayoutParams.WRAP_CONTENT, RelativeLayout.LayoutParams.WRAP_CONTENT);
        dpadParams.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        dpadParams.addRule(RelativeLayout.ALIGN_PARENT_LEFT);
        dpadParams.setMargins(80,50,0,80);
        dpadLayout.setLayoutParams(dpadParams);

        dpadLayout.addView(new Space(this), new GridLayout.LayoutParams(GridLayout.spec(0), GridLayout.spec(0)));
        dpadLayout.addView(btnUp, createGridParams(0,1));
        dpadLayout.addView(new Space(this), new GridLayout.LayoutParams(GridLayout.spec(0), GridLayout.spec(2)));
        dpadLayout.addView(btnLeft, createGridParams(1,0));
        dpadLayout.addView(new Space(this), new GridLayout.LayoutParams(GridLayout.spec(1), GridLayout.spec(1)));
        dpadLayout.addView(btnRight, createGridParams(1,2));
        dpadLayout.addView(new Space(this), new GridLayout.LayoutParams(GridLayout.spec(2), GridLayout.spec(0)));
        dpadLayout.addView(btnDown, createGridParams(2,1));
        dpadLayout.addView(new Space(this), new GridLayout.LayoutParams(GridLayout.spec(2), GridLayout.spec(2)));

        RelativeLayout.LayoutParams fireParams = new RelativeLayout.LayoutParams(160,160);
        fireParams.addRule(RelativeLayout.ALIGN_PARENT_BOTTOM);
        fireParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        fireParams.setMargins(0,0,100,100);
        btnFire.setLayoutParams(fireParams);

        RelativeLayout.LayoutParams resetParams = new RelativeLayout.LayoutParams(120,120);
        resetParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        resetParams.addRule(RelativeLayout.ALIGN_PARENT_RIGHT);
        resetParams.setMargins(0,80,80,0);
        btnReset.setLayoutParams(resetParams);

        overlay.addView(dpadLayout);
        overlay.addView(btnFire);
        RelativeLayout.LayoutParams romParams = new RelativeLayout.LayoutParams(140,120);
        romParams.addRule(RelativeLayout.ALIGN_PARENT_TOP);
        romParams.addRule(RelativeLayout.ALIGN_PARENT_LEFT);
        romParams.setMargins(80,80,0,0);
        btnRom.setLayoutParams(romParams);

        overlay.addView(btnReset);
        overlay.addView(btnRom);

        btnUp.setOnTouchListener((v,e)-> { handleTouch(e,1,0,0,0,0); return true; });
        btnDown.setOnTouchListener((v,e)-> { handleTouch(e,0,1,0,0,0); return true; });
        btnLeft.setOnTouchListener((v,e)-> { handleTouch(e,0,0,1,0,0); return true; });
        btnRight.setOnTouchListener((v,e)-> { handleTouch(e,0,0,0,1,0); return true; });
        btnFire.setOnTouchListener((v,e)-> { handleTouch(e,0,0,0,0,1); return true; });
        btnReset.setOnTouchListener((v,e)-> { if (e.getAction()==MotionEvent.ACTION_DOWN) nativeOnReset(); return true; });
        btnRom.setOnTouchListener((v,e)-> { if (e.getAction()==MotionEvent.ACTION_DOWN) openRomPicker(); return true; });
        return overlay;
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

    private void handleTouch(MotionEvent event, int up, int down, int left, int right, int fire) {
        if (event.getAction() == MotionEvent.ACTION_DOWN) nativeOnJoystick(up,down,left,right,fire);
        else if (event.getAction() == MotionEvent.ACTION_UP) nativeOnJoystick(0,0,0,0,0);
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        stopRenderThread();                 // ✅ لا تتجاهل السطح الجديد
        surfaceValid = true;
        nativeOnSurfaceCreated(holder.getSurface());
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
            nativeOnFrame();
            try {
                Thread.sleep(16);
            } catch (InterruptedException e) {
                break;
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