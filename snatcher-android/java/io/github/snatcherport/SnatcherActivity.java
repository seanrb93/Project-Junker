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

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.zip.ZipInputStream;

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

    /** Keeps the dialogue log on a second screen, if there is one, up to date, and sees if the settings want files. */
    private final Runnable second = new Runnable() {
        @Override
        public void run() {
            handler.removeCallbacks(this);
            secondScreen.update();
            if (nativeWantsExtras() && !choosing) {
                chooseExtras();
            }
            handler.postDelayed(this, 200);
        }
    };

    static native boolean nativeSecond(int kind);

    static native String[] nativeLog(int from);

    /** The game's own letters, 8 rows of pixels each from code 32, or null until the game has loaded them. */
    static native byte[] nativeFont();

    private static final int CHOOSE_DISC = 1, CHOOSE_EXTRAS = 2;

    /** Asks for the disc image, or its .cue and .bin together. The game calls this from its own thread. */
    public void chooseDisc() {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (!openPicker(CHOOSE_DISC)) {
                    nativeChosen(new String[0], new int[0], "THIS DEVICE HAS NO FILE PICKER.");
                }
            }
        });
    }

    private boolean openPicker(int request) {
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        i.addCategory(Intent.CATEGORY_OPENABLE);
        // no type of file is registered for disc images, and .tsv files get all sorts
        i.setType("*/*");
        i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        try {
            startActivityForResult(i, request);
            return true;
        } catch (ActivityNotFoundException e) {
            return false;
        }
    }

    /** from asking for the files until they've been read */
    private volatile boolean choosing;

    /** Asks for subtitles.tsv and hints.tsv, or the .zip they come in. */
    private void chooseExtras() {
        choosing = openPicker(CHOOSE_EXTRAS);
        if (!choosing) {
            nativeExtras("", new byte[0][], "This device has no file picker");
        }
    }

    /** Far more than either file needs: a disc image picked by mistake isn't read to its end, nor a folder of photos. */
    private static final int MOST = 4 << 20;

    private void readExtras(List<Uri> uris) {
        List<byte[]> files = new ArrayList<>();
        int total = 0;
        try {
            for (Uri u : uris) {
                if (total > 4 * MOST) {
                    break;
                }
                try (InputStream in = getContentResolver().openInputStream(u)) {
                    byte[] file = in == null ? null : read(in);
                    if (file == null) {
                        continue;
                    }
                    if (file.length < 2 || file[0] != 'P' || file[1] != 'K') {
                        files.add(file);
                        total += file.length;
                        continue;
                    }
                    ZipInputStream zip = new ZipInputStream(new ByteArrayInputStream(file));
                    while (total <= 4 * MOST && zip.getNextEntry() != null) {
                        byte[] inside = read(zip);
                        if (inside == null) {
                            break;
                        }
                        files.add(inside);
                        total += inside.length;
                    }
                }
            }
        } catch (Exception e) {
            nativeExtras("", new byte[0][], "Couldn't read that file");
            return;
        }
        // where the disc image is: see android_main
        File dir = getExternalFilesDir(null);
        nativeExtras((dir == null ? getFilesDir() : dir).getPath(), files.toArray(new byte[0][]), null);
    }

    /** All there is, or null if it's more than MOST. */
    private static byte[] read(InputStream in) throws IOException {
        ByteArrayOutputStream all = new ByteArrayOutputStream();
        byte[] some = new byte[1 << 16];
        for (int n; (n = in.read(some)) > 0; ) {
            if (all.size() + n > MOST) {
                return null;
            }
            all.write(some, 0, n);
        }
        return all.toByteArray();
    }

    private static native boolean nativeWantsExtras();

    /** Hands the game what was in the files, and the folder they go in, or why they couldn't be read. */
    private static native void nativeExtras(String dir, byte[][] files, String error);

    @Override
    protected void onActivityResult(final int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == CHOOSE_EXTRAS) {
            // a second tap made while the picker was coming up
            nativeWantsExtras();
            choosing = result == RESULT_OK;
        }
        if (request != CHOOSE_DISC && !choosing) {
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
                if (request == CHOOSE_DISC) {
                    openChosen(uris);
                } else {
                    try {
                        readExtras(uris);
                    } finally {
                        choosing = false;
                    }
                }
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
                } catch (IOException ignored) {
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
