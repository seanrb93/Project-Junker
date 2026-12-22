package io.github.snatcherport;

import android.app.Activity;
import android.app.Presentation;
import android.content.Context;
import android.graphics.Color;
import android.hardware.display.DisplayManager;
import android.os.Bundle;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.util.TypedValue;
import android.view.Display;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.BaseAdapter;
import android.widget.ListView;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.List;

/** The dialogue log on a device's second screen: it follows the talk, and scrolls with a finger. */
class SecondScreen {
    private static final int NONE = 0, EXTERNAL = 1, BUILT_IN = 2;

    private final Activity activity;
    /** what's been said, a page each, and the page being printed: rows with their colour's digit first */
    private final List<CharSequence> pages = new ArrayList<>();
    private String current = "";
    private Log shown;

    SecondScreen(Activity activity) {
        this.activity = activity;
    }

    /** Looks at what's connected and what's been said since; called a few times a second. */
    void update() {
        Display own = activity.getWindowManager().getDefaultDisplay();
        Display second = find(own);
        int kind = second == null ? NONE : builtIn(second, own) ? BUILT_IN : EXTERNAL;
        boolean wanted = SnatcherActivity.nativeSecond(kind);
        // (Android closes it by itself when its screen goes)
        if (shown != null && (!wanted || !shown.isShowing() || shown.getDisplay().getDisplayId() != second.getDisplayId())) {
            hide();
        }
        if (!wanted) {
            return;
        }
        boolean changed = fetch();
        if (shown == null) {
            Log log = new Log(activity, second);
            try {
                log.show();
                shown = log;
            } catch (WindowManager.InvalidDisplayException e) {
                // gone since; looked for again next time
            }
        } else if (changed) {
            shown.adapter.notifyDataSetChanged();
        }
    }

    void hide() {
        if (shown != null) {
            shown.dismiss();
            shown = null;
        }
    }

    /** Android gives all of a device's own screens the same name, and others their maker's. */
    private static boolean builtIn(Display d, Display own) {
        return d.getName().equals(own.getName());
    }

    private Display find(Display own) {
        DisplayManager m = (DisplayManager) activity.getSystemService(Context.DISPLAY_SERVICE);
        Display other = null;
        for (Display d : m.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION)) {
            // some devices list the game's own too
            if (d.getDisplayId() == own.getDisplayId() || d.getState() == Display.STATE_OFF) {
                continue;
            }
            // the device's own comes before a TV, which Android lists first
            if (builtIn(d, own)) {
                return d;
            }
            if (other == null) {
                other = d;
            }
        }
        return other;
    }

    private boolean fetch() {
        String[] got = SnatcherActivity.nativeLog(pages.size());
        if (got == null || got.length == 2 && got[1].equals(current)) {
            return false;
        }
        current = got[1];
        for (int i = 2; i < got.length; i++) {
            pages.add(coloured(got[i]));
        }
        return true;
    }

    /** The game's own colours, as in its log: names, key words, and lines spoken rather than printed. */
    private static CharSequence coloured(String page) {
        SpannableStringBuilder b = new SpannableStringBuilder();
        for (String row : page.split("\n")) {
            if (row.isEmpty()) {
                continue;
            }
            int colour = row.charAt(0) == '2' ? 0xFFFFFF00 : row.charAt(0) == '3' ? 0xFFFF7490 : row.charAt(0) == '5' ? 0xFF80C8FF : Color.WHITE;
            if (b.length() > 0) {
                b.append('\n');
            }
            int from = b.length();
            b.append(row, 1, row.length());
            b.setSpan(new ForegroundColorSpan(colour), from, b.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        return b;
    }

    private class Log extends Presentation {
        final Pages adapter = new Pages();

        Log(Context context, Display display) {
            super(context, display);
        }

        @Override
        protected void onCreate(Bundle state) {
            super.onCreate(state);
            // never the focus: a controller's buttons stay with the game
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_FULLSCREEN);
            ListView list = new ListView(getContext());
            list.setBackgroundColor(Color.BLACK);
            list.setDivider(null);
            list.setSelector(android.R.color.transparent);
            list.setStackFromBottom(true);
            // follows the newest line, unless the player has scrolled back
            list.setTranscriptMode(ListView.TRANSCRIPT_MODE_NORMAL);
            list.setAdapter(adapter);
            // clear of the navigation bar, which a window without the focus can't hide
            list.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
                @Override
                public WindowInsets onApplyWindowInsets(View v, WindowInsets i) {
                    v.setPadding(i.getSystemWindowInsetLeft(), i.getSystemWindowInsetTop(), i.getSystemWindowInsetRight(), i.getSystemWindowInsetBottom());
                    return i;
                }
            });
            setContentView(list);
        }
    }

    private class Pages extends BaseAdapter {
        @Override
        public int getCount() {
            return pages.size() + (current.isEmpty() ? 0 : 1);
        }

        @Override
        public CharSequence getItem(int i) {
            return i < pages.size() ? pages.get(i) : coloured(current);
        }

        @Override
        public long getItemId(int i) {
            return i;
        }

        @Override
        public boolean isEnabled(int i) {
            return false;
        }

        @Override
        public View getView(int i, View old, ViewGroup list) {
            TextView t = (TextView) old;
            if (t == null) {
                t = new TextView(list.getContext());
            }
            // the game's longest rows, some 40 letters, fit across; set each time, as the screen can turn
            float size = list.getResources().getDisplayMetrics().widthPixels / 22f;
            t.setTextSize(TypedValue.COMPLEX_UNIT_PX, size);
            t.setPadding((int) size, (int) (size / 2), (int) size, (int) (size / 2));
            t.setText(getItem(i));
            return t;
        }
    }
}
