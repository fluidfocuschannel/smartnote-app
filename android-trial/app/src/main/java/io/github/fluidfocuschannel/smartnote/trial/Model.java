package io.github.fluidfocuschannel.smartnote.trial;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.MessageDigest;
import java.util.function.LongConsumer;

/** Fetches SmolLM2 once, and keeps it only if its fingerprint is right. */
final class Model {
    // The same file as the desktop app: engine/src/download.rs.
    private static final String ADDRESS = "https://huggingface.co/unsloth/SmolLM2-360M-Instruct-GGUF/resolve/391ed11137586e383b1be0fab9acf01d282c2e11/SmolLM2-360M-Instruct-Q4_K_M.gguf";
    private static final String SHA256 = "16c7f1667fea34bacad196a57b548effcb37614db4ab5677a20c8c7b823b9e63";
    private static final long MOST = 400_000_000;
    static final long ABOUT = 271_000_000;

    static File file(File folder) {
        return new File(folder, "smollm2-360m-instruct-q4_k_m.gguf");
    }

    /** A download that was cut off carries on from where it was. */
    static void fetch(File to, LongConsumer progress) throws Exception {
        File part = new File(to.getPath() + ".part");
        HttpURLConnection web = (HttpURLConnection) new URL(ADDRESS).openConnection();
        web.setConnectTimeout(20_000);
        web.setReadTimeout(30_000);
        web.setRequestProperty("Accept-Encoding", "identity");
        long have = part.length();
        if (have > 0) web.setRequestProperty("Range", "bytes=" + have + "-");
        try {
            int answer = web.getResponseCode();
            if (answer != 200 && answer != 206 && answer != 416) {
                throw new IOException("the server answered " + answer);
            }
            if (answer != 416) {
                long done = answer == 206 ? have : 0;
                long length = web.getContentLengthLong();
                long total = length < 0 ? -1 : done + length;
                try (InputStream in = web.getInputStream();
                        FileOutputStream out = new FileOutputStream(part, answer == 206)) {
                    byte[] piece = new byte[1 << 17];
                    for (int n; (n = in.read(piece)) > 0; ) {
                        done += n;
                        if (done > MOST) throw new IOException("the file is too large");
                        out.write(piece, 0, n);
                        progress.accept(done);
                    }
                }
                if (total >= 0 && done < total) throw new IOException("the connection ended early");
            }
        } finally {
            web.disconnect();
        }
        if (!SHA256.equals(fingerprint(part))) {
            part.delete();
            throw new IOException("the file was damaged on the way");
        }
        if (!part.renameTo(to)) throw new IOException("the file could not be saved");
    }

    private static String fingerprint(File file) throws Exception {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        try (InputStream in = new FileInputStream(file)) {
            byte[] piece = new byte[1 << 20];
            for (int n; (n = in.read(piece)) > 0; ) hash.update(piece, 0, n);
        }
        StringBuilder text = new StringBuilder();
        for (byte b : hash.digest()) text.append(String.format("%02x", b));
        return text.toString();
    }

    private Model() {}
}
