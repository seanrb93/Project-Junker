package io.github.snatcherport;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.view.InputDevice;
import android.view.InputEvent;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.WindowManager;

import org.libsdl.app.SDL;
import org.libsdl.app.SDLControllerManager;

import java.util.ArrayList;
import java.util.List;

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
        handler.post(second);
    }

    @Override
    protected void onPause() {
        handler.removeCallbacks(screen);
        super.onPause();
    }

    @Override
    protected void onStop() {
        // not in onPause: Android pauses the game for as long as the player uses something else beside it
        handler.removeCallbacks(second);
        secondScreen.hide();
        super.onStop();
    }

    private final SecondScreen secondScreen = new SecondScreen(this);

    /** Keeps the dialogue log on a second screen, if there is one, up to date. */
    private final Runnable second = new Runnable() {
        @Override
        public void run() {
            handler.removeCallbacks(this);
            secondScreen.update();
            handler.postDelayed(this, 200);
        }
    };

    static native boolean nativeSecond(int kind);

    static native String[] nativeLog(int from);

    /** The game's own letters, 8 rows of pixels each from code 32, or null until the game has loaded them. */
    static native byte[] nativeFont();

    private static final int CHOOSE_DISC = 1;

    /** Asks for the disc image, or its .cue and .bin together. The game calls this from its own thread. */
    public void chooseDisc() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                // no type of file is registered for disc images
                i.setType("*/*");
                i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                try {
                    startActivityForResult(i, CHOOSE_DISC);
                } catch (ActivityNotFoundException e) {
                    nativeChosen(new String[0], new int[0], "THIS DEVICE HAS NO FILE PICKER.");
                }
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != CHOOSE_DISC) {
            return;
        }
        final List<Uri> uris = new ArrayList<>();
        if (result == RESULT_OK && data != null) {
            ClipData several = data.getClipData();
            for (int i = 0; several != null && i < several.getItemCount(); i++) {
                uris.add(several.getItemAt(i).getUri());
            }
            if (uris.isEmpty() && data.getData() != null) {
                uris.add(data.getData());
            }
        }
        // a file kept online is fetched as it's opened
        new Thread(new Runnable() {
            @Override
            public void run() {
                openChosen(uris);
            }
        }).start();
    }

    private void openChosen(List<Uri> uris) {
        List<String> names = new ArrayList<>();
        List<ParcelFileDescriptor> files = new ArrayList<>();
        try {
            for (Uri u : uris) {
                String name = null;
                try (Cursor c = getContentResolver().query(u, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                    if (c != null && c.moveToFirst()) {
                        name = c.getString(0);
                    }
                }
                ParcelFileDescriptor f = getContentResolver().openFileDescriptor(u, "r");
                if (f != null) {
                    files.add(f);
                    names.add(name == null ? "" : name);
                }
            }
        } catch (Exception e) {
            for (ParcelFileDescriptor f : files) {
                try {
                    f.close();
                } catch (java.io.IOException ignored) {
                    // it was only being read
                }
            }
            nativeChosen(new String[0], new int[0], "CAN'T OPEN THAT FILE: " + e.getMessage());
            return;
        }
        int[] fds = new int[files.size()];
        for (int i = 0; i < fds.length; i++) {
            fds[i] = files.get(i).detachFd();
        }
        nativeChosen(names.toArray(new String[0]), fds, null);
    }

    /** Hands the game the files, or why there are none. The descriptors are the game's to close. */
    private static native void nativeChosen(String[] names, int[] fds, String error);

    /**
     * Android can end an activity it means to start again, such as while the file picker is over it. The game's thread
     * doesn't stop for that and there's one to a process, so the process goes too: the next start is a clean one, and
     * is still given what was picked.
     */
    @Override
    protected void onDestroy() {
        android.os.Process.killProcess(android.os.Process.myPid());
        super.onDestroy();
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
