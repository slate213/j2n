package dev.j2n;

import java.io.FileOutputStream;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.Properties;

public final class Loader {
    private static volatile boolean loaded;

    private Loader() {
    }

    public static void ensure() {
        if (!loaded) {
            init();
        }
    }

    private static synchronized void init() {
        if (loaded) {
            return;
        }
        try {
            Properties p = new Properties();
            InputStream cfg = Loader.class.getResourceAsStream("loader.properties");
            if (cfg == null) {
                throw new IllegalStateException("loader.properties not found");
            }
            try {
                p.load(cfg);
            } finally {
                cfg.close();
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
                Path dir = Paths.get(System.getProperty("java.io.tmpdir"), "j2n-" + hash);
                Files.createDirectories(dir);
                Path lib = dir.resolve(name);
                if (!Files.exists(lib) || Files.size(lib) == 0) {
                    InputStream in = Loader.class.getResourceAsStream("/" + file);
                    if (in == null) {
                        throw new IllegalStateException("native library resource not found: " + file);
                    }
                    Path tmp = dir.resolve(name + "." + System.nanoTime() + ".tmp");
                    try {
                        FileOutputStream out = new FileOutputStream(tmp.toFile());
                        try {
                            byte[] buf = new byte[65536];
                            int n;
                            while ((n = in.read(buf)) > 0) {
                                out.write(buf, 0, n);
                            }
                        } finally {
                            out.close();
                        }
                    } finally {
                        in.close();
                    }
                    try {
                        Files.move(tmp, lib, StandardCopyOption.REPLACE_EXISTING);
                    } catch (Throwable t) {
                        Files.deleteIfExists(tmp);
                        if (!Files.exists(lib) || Files.size(lib) == 0) {
                            throw t;
                        }
                    }
                }
                System.load(lib.toAbsolutePath().toString());
            }
            loaded = true;
        } catch (Throwable t) {
            throw new RuntimeException("j2n: failed to load native library", t);
        }
    }
}
