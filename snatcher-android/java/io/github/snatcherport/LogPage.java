package io.github.snatcherport;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.view.View;

/**
 * A page of the dialogue log in the game's own letters and colours, each letter where the game put it. A row is its colour's
 * digit, then each letter followed by the character 256 past its x.
 */
class LogPage extends View {
    /** in the game's pixels: the width shown, where it starts (the game's text begins at 16) and a row's height */
    private static final int WIDTH = 248, LEFT = 8, ROW = 9;

    private final byte[] font;
    private final Paint paint = new Paint();
    private String[] rows = {};

    LogPage(Context context, byte[] font) {
        super(context);
        this.font = font;
    }

    void show(String page) {
        rows = page.split("\n");
        requestLayout();
        invalidate();
    }

    @Override
    protected void onMeasure(int width, int height) {
        int w = MeasureSpec.getSize(width);
        // a row's space after each page
        setMeasuredDimension(w, (rows.length + 1) * ROW * w / WIDTH);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        float scale = getWidth() / (float) WIDTH;
        for (int r = 0; r < rows.length; r++) {
            String row = rows[r];
            paint.setColor(colour(row.isEmpty() ? '1' : row.charAt(0)));
            for (int i = 1; i + 1 < row.length(); i += 2) {
                int letter = (row.charAt(i) - 32) * 8, x = row.charAt(i + 1) - 256 - LEFT;
                for (int y = 0; y < 8; y++) {
                    int top = Math.round((ROW / 2 + r * ROW + y) * scale), bottom = Math.round((ROW / 2 + r * ROW + y + 1) * scale);
                    int bits = font[letter + y];
                    for (int from = 0; from < 8; from++) {
                        int to = from;
                        while (to < 8 && (bits & 0x80 >> to) != 0) {
                            to++;
                        }
                        if (to > from) {
                            canvas.drawRect(Math.round((x + from) * scale), top, Math.round((x + to) * scale), bottom, paint);
                            from = to;
                        }
                    }
                }
            }
        }
    }

    /** The game's own colours, as in its log: names, key words, and lines spoken rather than printed. */
    private static int colour(char digit) {
        switch (digit) {
            case '2': return 0xFFFFFF00;
            case '3': return 0xFFFF7490;
            case '5': return 0xFF80C8FF;
            default: return 0xFFFFFFFF;
        }
    }
}
