package procraft.build;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertThrows;

import java.util.List;
import org.junit.Test;

public class AppVersionTest {
    private static int code(String version, String listed, List<String> abis) {
        return AppVersion.code(version, "app.version", listed, "app.versionCode", abis);
    }

    private static final List<String> BOTH = List.of("arm64-v8a", "x86_64");

    @Test
    public void preReleasesComeBeforeTheirRelease() {
        assertEquals(1010, code("0.0.1-beta", null, BOTH));
        assertEquals(1020, code("0.0.1-beta.2", null, BOTH));
        assertEquals(1990, code("0.0.1", null, BOTH));
        assertEquals(100010, code("0.1.0-beta", null, BOTH));
        assertEquals(8010, code("0.0.8-beta", "801", BOTH));
    }

    @Test
    public void aOneAbiBuildEndsInItsDigit() {
        assertEquals(1011, code("0.0.1-alpha", null, List.of("armeabi-v7a")));
        assertEquals(1012, code("0.0.1-alpha", null, List.of("arm64-v8a")));
        assertEquals(1013, code("0.0.1-alpha", null, List.of("x86_64")));
    }

    @Test
    public void aNightlyKeepsItsVersionsCode() {
        assertEquals(code("0.0.8-beta", null, BOTH), code("0.0.8-beta-nightly.20261205.3", null, BOTH));
    }

    @Test
    public void theListedCodeMustAgree() {
        assertThrows(IllegalArgumentException.class, () -> code("0.0.8-beta", "802", BOTH));
        assertThrows(IllegalArgumentException.class, () -> code("0.0.8-beta", "eight", BOTH));
    }

    @Test
    public void badVersionsAreRefused() {
        assertThrows(IllegalArgumentException.class, () -> code("1.2", null, BOTH));
        assertThrows(IllegalArgumentException.class, () -> code("0.100.0", null, BOTH));
        assertThrows(IllegalArgumentException.class, () -> code("0.0.1-beta.99", null, BOTH));
    }
}
