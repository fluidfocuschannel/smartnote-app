package io.github.fluidfocuschannel.smartnote.trial;

import android.app.Activity;
import android.app.ActivityManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ProgressBar;
import android.widget.TextView;
import java.io.File;
import java.util.Locale;

/** One screen: download the model, correct a note, show how long it took. */
public class MainActivity extends Activity {
    private static final String NOTE =
            "Yesterday I woud lik to buy grosseries but the shop were closed. "
                    + "He have to pay the ren early for 2 room. "
                    + "Meena are coming on Friday at 6 pm, please tell her to bring the key. "
                    + "I needs to call the plumber tomorow becuase the tap is leaking.";

    private enum Doing { NOTHING, DOWNLOADING, CORRECTING }

    private TextView status, corrected, times;
    private EditText note;
    private Button go;
    private ProgressBar bar;
    private View results;
    private File model;
    private Doing doing = Doing.NOTHING;
    private long started;
    private int runs;
    private String report = "";

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.main);
        status = findViewById(R.id.status);
        corrected = findViewById(R.id.corrected);
        times = findViewById(R.id.times);
        note = findViewById(R.id.note);
        go = findViewById(R.id.go);
        bar = findViewById(R.id.bar);
        results = findViewById(R.id.results);
        model = Model.file(getFilesDir());
        if (state == null) note.setText(NOTE);
        go.setOnClickListener(v -> {
            if (doing == Doing.CORRECTING) Engine.stop();
            else if (doing == Doing.NOTHING && model.exists()) correct();
            else if (doing == Doing.NOTHING) download();
        });
        findViewById(R.id.copy).setOnClickListener(v -> {
            getSystemService(ClipboardManager.class)
                    .setPrimaryClip(ClipData.newPlainText("SmartNote trial", report));
            status.setText("Copied. Paste it into the chat with Claude.");
        });
        idle(model.exists()
                ? "Ready. Change the note if you like, then tap Correct note."
                : "First, download the language model once (271 MB). Wi-Fi is best. Keep this app open until it finishes.");
    }

    @Override
    protected void onDestroy() {
        if (doing == Doing.CORRECTING) Engine.stop();
        super.onDestroy();
    }

    private void idle(String message) {
        doing = Doing.NOTHING;
        status.setText(message);
        bar.setVisibility(View.GONE);
        go.setEnabled(true);
        go.setText(model.exists() ? "Correct note" : "Download the model");
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    private void busy(Doing what) {
        doing = what;
        started = SystemClock.elapsedRealtime();
        bar.setVisibility(View.VISIBLE);
        bar.setMax(1000);
        bar.setProgress(0);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    private void download() {
        busy(Doing.DOWNLOADING);
        go.setEnabled(false);
        status.setText("Downloading…");
        long[] shown = {0};
        new Thread(() -> {
            String problem = null;
            try {
                Model.fetch(model, done -> {
                    long now = SystemClock.elapsedRealtime();
                    if (now - shown[0] < 250) return;
                    shown[0] = now;
                    runOnUiThread(() -> {
                        if (doing != Doing.DOWNLOADING) return;
                        bar.setProgress((int) Math.min(1000, done * 1000 / Model.ABOUT));
                        status.setText("Downloading: " + done / 1_000_000 + " of 271 MB");
                    });
                });
            } catch (Exception e) {
                problem = e.getMessage() == null ? e.toString() : e.getMessage();
            }
            String message = problem == null
                    ? "Ready. Change the note if you like, then tap Correct note."
                    : "The download stopped: " + problem + ". Check the internet and tap again. It carries on from where it was.";
            runOnUiThread(() -> idle(message));
        }).start();
    }

    private void correct() {
        String text = note.getText().toString();
        if (text.trim().isEmpty()) {
            status.setText("Write a note first.");
            return;
        }
        getSystemService(InputMethodManager.class).hideSoftInputFromWindow(note.getWindowToken(), 0);
        note.clearFocus();
        busy(Doing.CORRECTING);
        go.setText("Stop");
        results.setVisibility(View.GONE);
        tick();
        // The engine needs more stack than Android gives by default.
        new Thread(null, () -> {
            String answer;
            try {
                answer = Engine.correct(model.getPath(), text);
            } catch (Throwable e) {
                answer = "!" + e;
            }
            String got = answer;
            runOnUiThread(() -> show(text, got));
        }, "correct", 16 << 20).start();
    }

    private void tick() {
        if (doing != Doing.CORRECTING) return;
        int progress = Engine.progress();
        int done = progress >> 16, total = progress & 0xffff;
        String step = total == 0 ? "Checking the spelling" : "Sentence " + Math.min(done + 1, total) + " of " + total;
        status.setText(step + " · " + seconds(SystemClock.elapsedRealtime() - started));
        bar.setIndeterminate(total == 0);
        if (total > 0) bar.setProgress(done * 1000 / total);
        status.postDelayed(this::tick, 200);
    }

    private void show(String typed, String answer) {
        long all = SystemClock.elapsedRealtime() - started;
        bar.setIndeterminate(false);
        if (answer.startsWith("!")) {
            idle(switch (answer) {
                case "!stopped" -> "Stopped.";
                case "!too long" -> "That note is too long. Four pages is the most.";
                case "!processor" -> "This phone's processor is too old for the model.";
                default -> "Something went wrong: " + answer.substring(1);
            });
            return;
        }
        runs++;
        int line = answer.indexOf('\n');
        String[] parts = answer.substring(0, line).split(" ");
        String right = answer.substring(line + 1);
        long opened = Long.parseLong(parts[0]);
        int words = typed.trim().split("\\s+").length;
        String took = seconds(all) + " for " + words + " words"
                + "\nOpening the model: " + (opened < 20 ? "already open" : seconds(opened))
                + "\nSpelling: " + seconds(Long.parseLong(parts[1]))
                + "\nGrammar: " + seconds(Long.parseLong(parts[2]));
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        getSystemService(ActivityManager.class).getMemoryInfo(memory);
        String chip = Build.VERSION.SDK_INT >= 31 ? Build.SOC_MODEL : Build.HARDWARE;
        report = "SmartNote trial, try " + runs + "\n" + Build.MANUFACTURER + " " + Build.MODEL
                + ", " + chip + ", " + Math.round(memory.totalMem / 1e9) + " GB memory, Android "
                + Build.VERSION.RELEASE + "\n" + took + "\n\nTyped: " + typed + "\n\nCorrected: " + right;
        corrected.setText(right);
        times.setText(took);
        results.setVisibility(View.VISIBLE);
        idle("Done in " + seconds(all) + ".");
    }

    private static String seconds(long ms) {
        return String.format(Locale.ENGLISH, "%.1f seconds", ms / 1000.0);
    }
}
