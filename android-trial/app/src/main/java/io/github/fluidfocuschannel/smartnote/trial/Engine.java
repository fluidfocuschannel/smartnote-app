package io.github.fluidfocuschannel.smartnote.trial;

/** SmartNote's correction engine, written in Rust. See native/src/lib.rs. */
final class Engine {
    static { System.loadLibrary("trial"); }

    static native String correct(String model, String note);

    static native int progress();

    static native void stop();

    private Engine() {}
}
