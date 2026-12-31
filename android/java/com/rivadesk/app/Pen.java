package com.rivadesk.app;

import android.accessibilityservice.AccessibilityService;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.os.Build;
import android.os.SystemClock;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import java.util.ArrayDeque;

/** Bağlanan kişinin bu telefonun ekranına çizdikleri. Dokunmalar altına geçer, çizgiler kendiliğinden silinir. */
final class Pen extends View {
    private static final int FADE = 6000, MAX = 200;

    private static final class Line {
        final Path path = new Path();
        long last;
    }

    private final AccessibilityService service;
    private final WindowManager windows;
    private final ArrayDeque<Line> lines = new ArrayDeque<>();
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int[] at = new int[2];
    private boolean shown;
    private final Runnable fade = this::fade;

    Pen(AccessibilityService s) {
        super(s);
        service = s;
        windows = s.getSystemService(WindowManager.class);
        paint.setColor(0xffff2d3a);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setStrokeJoin(Paint.Join.ROUND);
        paint.setStrokeWidth(5 * s.getResources().getDisplayMetrics().density);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    /** `job`: "1 x y x y …"; ilk sayı yeni çizgi mi, noktalar 0-65535. */
    void add(String job) {
        show();
        String[] p = job.split(" ");
        Line line = lines.peekLast();
        boolean begin = line == null || p[0].equals("1");
        if (begin) {
            if (lines.size() >= MAX) lines.pollFirst();
            lines.add(line = new Line());
        }
        for (int i = 1; i + 1 < p.length; i += 2) {
            float x = Integer.parseInt(p[i]) / 65535f, y = Integer.parseInt(p[i + 1]) / 65535f;
            if (line.path.isEmpty()) {
                line.path.moveTo(x, y);
                // Tek nokta da görünsün.
                line.path.lineTo(x + 0.0001f, y);
            } else {
                line.path.lineTo(x, y);
            }
        }
        line.last = SystemClock.uptimeMillis();
        invalidate();
        removeCallbacks(fade);
        postDelayed(fade, 500);
    }

    private void fade() {
        long now = SystemClock.uptimeMillis();
        lines.removeIf(l -> now - l.last > FADE);
        invalidate();
        if (lines.isEmpty()) remove();
        else postDelayed(fade, 500);
    }

    private void show() {
        if (shown) return;
        WindowManager.LayoutParams p = new WindowManager.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                        | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                        | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
                PixelFormat.TRANSLUCENT);
        if (Build.VERSION.SDK_INT >= 30) {
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
            p.setFitInsetsTypes(0);
        } else if (Build.VERSION.SDK_INT >= 28) {
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        }
        windows.addView(this, p);
        shown = true;
    }

    void remove() {
        removeCallbacks(fade);
        lines.clear();
        if (shown) windows.removeView(this);
        shown = false;
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onDraw(Canvas c) {
        android.util.DisplayMetrics m = new android.util.DisplayMetrics();
        service.getSystemService(android.hardware.display.DisplayManager.class)
                .getDisplay(android.view.Display.DEFAULT_DISPLAY).getRealMetrics(m);
        getLocationOnScreen(at);
        android.graphics.Matrix scale = new android.graphics.Matrix();
        scale.setScale(m.widthPixels, m.heightPixels);
        scale.postTranslate(-at[0], -at[1]);
        Path p = new Path();
        for (Line l : lines) {
            l.path.transform(scale, p);
            c.drawPath(p, paint);
        }
    }
}
