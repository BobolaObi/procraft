package procraft.build;

import java.io.File;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Pocket's version code, by the tablet app's rules, and where cargo is. */
public final class AppVersion {
    private AppVersion() {}

    private static final Pattern NIGHTLY = Pattern.compile("-nightly\\.\\d{8}\\.[1-9]\\d*$");
    private static final Pattern VERSION = Pattern.compile("(\\d+)\\.(\\d+)\\.(\\d+)(-[0-9A-Za-z-]+?(\\.(\\d+))?)?");

    /**
     * The version code of {@code version} (named by the gradle property {@code property}): 0.0.1-beta
     * gives 101, 0.0.1-beta.2 102, 0.0.1 199, 0.1.0-beta 10001, so a pre-release comes before its
     * release and every release before the next version's pre-releases; times ten plus the ABI of a
     * one-ABI build (armeabi-v7a 1, arm64-v8a 2, x86_64 3; 0 for several), so each APK of a release
     * has its own code. A nightly ({@code <version>-nightly.<YYYYMMDD>.<n>}) keeps its version's
     * code. {@code listed}, the code the gradle property {@code listedProperty} gives (null: none),
     * must agree.
     */
    public static int code(String version, String property, String listed, String listedProperty, List<String> abis) {
        String released = NIGHTLY.matcher(version).replaceAll("");
        Matcher m = VERSION.matcher(released);
        if (!m.matches()) {
            throw new IllegalArgumentException(property + " " + version + " is not a version like 1.2.3, 1.2.3-beta or 1.2.3-beta.4");
        }
        int major = Integer.parseInt(m.group(1));
        int minor = Integer.parseInt(m.group(2));
        int patch = Integer.parseInt(m.group(3));
        Integer pre = m.group(4) == null ? null : orOne(parsed(m.group(6)));
        int preOrOne = pre == null ? 1 : pre;
        if (minor >= 100 || patch >= 100 || preOrOne < 1 || preOrOne > 98) {
            throw new IllegalArgumentException(property + " " + version + ": minor and patch must be under 100, and a pre-release's number 1 to 98");
        }
        int base = ((major * 100 + minor) * 100 + patch) * 100 + (pre == null ? 99 : pre);
        Integer listedCode = listed == null ? null : parsed(listed.trim());
        if (listed != null && (listedCode == null || listedCode != base)) {
            throw new IllegalArgumentException(
                "gradle.properties: " + listedProperty + "=" + listed + ", but version " + version + "'s is " + base + " (set both before tagging)");
        }
        int abi = abis.size() != 1 ? 0 : switch (abis.get(0)) {
            case "armeabi-v7a" -> 1;
            case "arm64-v8a" -> 2;
            case "x86_64" -> 3;
            default -> 0;
        };
        return base * 10 + abi;
    }

    /** {@code digits} as a number, or null when they are none (or too many). */
    private static Integer parsed(String digits) {
        if (digits == null) return null;
        try {
            return Integer.parseInt(digits);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** A pre-release's number: 1 when none is given. */
    private static int orOne(Integer n) {
        return n == null ? 1 : n;
    }

    /** rustup's {@code cargo} (Android Studio may not see rustup's PATH), else {@code cargo} from PATH; {@code override} (CARGO) first. */
    public static String cargoExecutable(String override) {
        if (override != null) return override;
        String exe = System.getProperty("os.name").toLowerCase().startsWith("windows") ? "cargo.exe" : "cargo";
        File rustup = new File(System.getProperty("user.home"), ".cargo/bin/" + exe);
        return rustup.isFile() ? rustup.getAbsolutePath() : exe;
    }
}
