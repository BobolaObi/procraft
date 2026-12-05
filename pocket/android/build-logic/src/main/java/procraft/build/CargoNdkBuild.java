package procraft.build;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import javax.inject.Inject;
import org.gradle.api.DefaultTask;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.provider.ListProperty;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.TaskAction;
import org.gradle.process.ExecOperations;

/** Builds {@code libprocraft_core.so} (release profile) for each ABI with cargo-ndk. */
public abstract class CargoNdkBuild extends DefaultTask {
    @Inject
    public abstract ExecOperations getExecOperations();

    @Input
    public abstract Property<String> getCargo();

    @Input
    public abstract Property<String> getWorkspaceDir();

    @Input
    public abstract Property<String> getNdkDir();

    @Input
    public abstract ListProperty<String> getAbis();

    @Input
    public abstract Property<Integer> getApiLevel();

    @Input
    public abstract Property<String> getAppVersion();

    @OutputDirectory
    public abstract DirectoryProperty getOutputDir();

    @TaskAction
    public void build() {
        String out = getOutputDir().get().getAsFile().getAbsolutePath();
        // the library mustn't hold the paths it was built in (panic locations name source files);
        // the standard library's source goes under the name rustc gives it without the rust-src
        // component (/rustc/<commit>/), as with it installed rustc names the local copy instead
        String cargoHomeSet = System.getenv("CARGO_HOME");
        String cargoHome = cargoHomeSet != null && !cargoHomeSet.isBlank()
            ? cargoHomeSet
            : new File(System.getProperty("user.home"), ".cargo").getAbsolutePath();
        String commit = rustc("-vV").lines()
            .filter(l -> l.startsWith("commit-hash:"))
            .findFirst()
            .map(l -> l.substring(l.indexOf(':') + 1).trim())
            .orElseThrow();
        String stdSource = new File(rustc("--print", "sysroot"), "lib/rustlib/src/rust").getAbsolutePath();
        List<String> remap = List.of(
            "--remap-path-prefix=" + new File(getWorkspaceDir().get()).getAbsolutePath() + "=/procraft",
            "--remap-path-prefix=" + cargoHome + "=/cargo",
            "--remap-path-prefix=" + stdSource + "=/rustc/" + commit + "/");
        List<String> command = new ArrayList<>(List.of(getCargo().get(), "ndk"));
        for (String abi : getAbis().get()) {
            command.add("-t");
            command.add(abi);
        }
        command.addAll(List.of(
            "--platform", getApiLevel().get().toString(), "-o", out, "build", "--release", "--locked", "-p", "procraft-core", "--lib"));
        getExecOperations().exec(spec -> {
            spec.setWorkingDir(getWorkspaceDir().get());
            spec.environment("ANDROID_NDK_HOME", getNdkDir().get());
            spec.environment("PROCRAFT_APP_VERSION", getAppVersion().get());
            spec.environment("CARGO_ENCODED_RUSTFLAGS", String.join("\u001f", remap));
            // never incremental: it splits the code differently, and the library would differ from a release's
            spec.environment("CARGO_INCREMENTAL", "0");
            // from Cargo.lock as it is: a build of the same commit elsewhere (F-Droid's) comes out the same
            spec.commandLine(command);
        });
        // only the app's library ships (cargo-ndk copies any other shared library cargo left)
        try (Stream<Path> files = Files.walk(Path.of(out))) {
            files.filter(Files::isRegularFile)
                .filter(p -> !p.getFileName().toString().equals("libprocraft_core.so"))
                .forEach(p -> p.toFile().delete());
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** What {@code rustc} prints for {@code args}, run where cargo runs it (the same toolchain). */
    private String rustc(String... args) {
        File cargoFile = new File(getCargo().get());
        String rustc = cargoFile.isAbsolute()
            ? new File(cargoFile.getParentFile(), cargoFile.getName().replace("cargo", "rustc")).getPath()
            : "rustc";
        ByteArrayOutputStream printed = new ByteArrayOutputStream();
        List<String> command = new ArrayList<>(List.of(rustc));
        command.addAll(List.of(args));
        getExecOperations().exec(spec -> {
            spec.setWorkingDir(getWorkspaceDir().get());
            spec.commandLine(command);
            spec.setStandardOutput(printed);
        });
        return printed.toString().trim();
    }
}
