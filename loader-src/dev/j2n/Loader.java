package dev.j2n;

import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;

public final class Loader {
    static {
        try (InputStream in = Loader.class.getResourceAsStream("/__J2N_LIB_ENTRY__")) {
            Path file = Files.createTempFile("j2n-", "__J2N_LIB_SUFFIX__");
            Files.copy(in, file, StandardCopyOption.REPLACE_EXISTING);
            System.load(file.toString());
        } catch (Throwable t) {
            throw new ExceptionInInitializerError(t);
        }
    }

    private Loader() {
    }

    public static void ensure() {
    }
}
