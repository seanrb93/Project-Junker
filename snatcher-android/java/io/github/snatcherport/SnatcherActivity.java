package io.github.snatcherport;

import android.app.NativeActivity;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.WindowManager;

import org.libsdl.app.SDL;
import org.libsdl.app.SDLControllerManager;

/**
 * The game's NativeActivity, plus SDL's controller support. SDL learns about controllers from Java: its Java side
 * lists the devices, and is handed their button and stick events here. The game's library leaves pad events
 * unhandled (see build_apk.py) so that they reach this class; everything else stays with the library.
 */
public class SnatcherActivity extends NativeActivity {
    @Override
    protected void onCreate(Bundle state) {
        // NativeActivity opens the library itself, without the start-up SDL needs to find its Java classes; load it
        // here first and run that (NativeActivity then gets the same copy)
        System.loadLibrary("snatcher_android");
        // once per process: SDL's set-up makes new locks each time, under a game thread that may still be running
        if (!sdlReady) {
            nativeInit();
            SDL.setupJNI();
            SDL.initialize();
            sdlReady = true;
        }
        SDL.setContext(this);
        super.onCreate(state);
    }

    private static boolean sdlReady;

    private static native void nativeInit();

    private static native boolean nativeResting();

    private final Handler handler = new Handler(Looper.getMainLooper());

    /** Keeps the screen on: the game can go a long while without a touch. A paused one needn't use up the battery. */
    private final Runnable screen = new Runnable() {
        @Override
        public void run() {
            if (nativeResting()) {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
            handler.postDelayed(this, 1000);
        }
    };

    @Override
    protected void onResume() {
        super.onResume();
        handler.post(screen);
    }

    @Override
    protected void onPause() {
        handler.removeCallbacks(screen);
        super.onPause();
    }

    private static boolean fromPad(InputEvent e) {
        int s = e.getSource();
        return (s & InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
            || (s & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK;
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent e) {
        // the buttons of a pad Android doesn't recognise can come as a keyboard's
        if (fromPad(e) || KeyEvent.isGamepadButton(e.getKeyCode())) {
            boolean ours = true;
            if (!SDLControllerManager.isDeviceSDLJoystick(e.getDeviceId())) {
                // e.g. a pad just unplugged
            } else if (e.getAction() == KeyEvent.ACTION_DOWN) {
                ours = SDLControllerManager.onNativePadDown(e.getDeviceId(), e.getKeyCode(), e.getScanCode());
            } else if (e.getAction() == KeyEvent.ACTION_UP) {
                ours = SDLControllerManager.onNativePadUp(e.getDeviceId(), e.getKeyCode(), e.getScanCode());
            }
            // a pad's B or Back must not close the game; volume keys and the like are the system's
            return ours || super.dispatchKeyEvent(e);
        }
        return super.dispatchKeyEvent(e);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent e) {
        if ((e.getSource() & InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK) {
            SDLControllerManager.handleJoystickMotionEvent(e);
            return true;
        }
        return super.dispatchGenericMotionEvent(e);
    }
}
