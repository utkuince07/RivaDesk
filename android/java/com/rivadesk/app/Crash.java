package com.rivadesk.app;

import android.content.Context;
import java.io.File;
import java.io.FileOutputStream;
import java.io.PrintWriter;

/** Uygulama çökerse nedenini saklar; kullanıcı isterse sorun bildirimine eklenir. */
final class Crash {
    private static boolean on;

    static void watch(Context c) {
        if (on) return;
        on = true;
        File f = new File(c.getFilesDir(), "hata.txt");
        Core.crashes(f.getPath());
        Thread.UncaughtExceptionHandler old = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((t, e) -> {
            try (PrintWriter w = new PrintWriter(new FileOutputStream(f))) {
                e.printStackTrace(w);
            } catch (java.io.IOException x) {
                android.util.Log.w("rivadesk", x);
            }
            if (old != null) old.uncaughtException(t, e);
        });
    }

    private Crash() {}
}
