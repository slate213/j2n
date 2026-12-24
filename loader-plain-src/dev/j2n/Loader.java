package dev.j2n;

public final class Loader {
    static {
        System.loadLibrary("__J2N_LIB_NAME__");
    }

    private Loader() {
    }

    public static void ensure() {
    }
}
