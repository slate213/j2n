package dev.j2n;

import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.Properties;
import java.util.UUID;

public final class Loader {
    private static boolean loaded;

    private Loader() {
    }

    public static synchronized void ensure() {
        if (loaded) {
            return;
        }
        try {
            Properties p = new Properties();
            try (InputStream in = Loader.class.getResourceAsStream("loader.properties")) {
                if (in == null) {
                    throw new IllegalStateException("loader.properties not found");
                }
                p.load(in);
            }
            String plain = p.getProperty("plain", "").trim();
            if (!plain.isEmpty()) {
                System.loadLibrary(plain);
            } else {
                String file = p.getProperty("file");
                String name = p.getProperty("name");
                String hash = p.getProperty("hash");
                if (file == null || name == null || hash == null) {
                    throw new IllegalStateException("bad loader.properties");
                }
                Path dir = Files.createDirectories(
                    Paths.get(System.getProperty("java.io.tmpdir"), "j2n-" + hash)
                );
                Path lib = dir.resolve(name);
                if (!Files.isRegularFile(lib) || Files.size(lib) == 0) {
                    extract(file, lib);
                }
                try {
                    System.load(lib.toAbsolutePath().toString());
                } catch (UnsatisfiedLinkError first) {
                    Path copy = dir.resolve(
                        UUID.randomUUID().toString().replace("-", "") + "-" + name
                    );
                    Files.copy(lib, copy, StandardCopyOption.REPLACE_EXISTING);
                    try {
                        System.load(copy.toAbsolutePath().toString());
                    } catch (UnsatisfiedLinkError second) {
                        second.addSuppressed(first);
                        throw second;
                    }
                }
            }
            loaded = true;
        } catch (Throwable t) {
            throw new RuntimeException("j2n: failed to load native library", t);
        }
    }

    private static void extract(String file, Path target) throws Exception {
        Path tmp = target.resolveSibling(
            target.getFileName() + "." + System.nanoTime() + ".tmp"
        );
        InputStream in = Loader.class.getResourceAsStream("/" + file);
        if (in == null) {
            throw new IllegalStateException("native library resource not found: " + file);
        }
        try (InputStream stream = in) {
            Files.copy(stream, tmp, StandardCopyOption.REPLACE_EXISTING);
        }
        try {
            Files.move(tmp, target, StandardCopyOption.REPLACE_EXISTING);
        } catch (Throwable t) {
            Files.deleteIfExists(tmp);
            if (!Files.isRegularFile(target) || Files.size(target) == 0) {
                throw t;
            }
        }
    }
}
