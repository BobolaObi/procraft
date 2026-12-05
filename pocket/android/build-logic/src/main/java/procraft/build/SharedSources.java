package procraft.build;

import java.io.File;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Comparator;
import java.util.stream.Stream;
import org.gradle.api.DefaultTask;
import org.gradle.api.GradleException;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.provider.ListProperty;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.InputFiles;
import org.gradle.api.tasks.Internal;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.PathSensitive;
import org.gradle.api.tasks.PathSensitivity;
import org.gradle.api.tasks.TaskAction;

/**
 * Copies the named source files of another module ({@code files}, paths under {@code from}) into a
 * generated source folder, so an app can compile the pieces of another app's code it shares (the
 * same package and names) without the whole of it.
 */
public abstract class SharedSources extends DefaultTask {
    @Internal
    public abstract DirectoryProperty getFrom();

    @Input
    public abstract ListProperty<String> getFiles();

    @OutputDirectory
    public abstract DirectoryProperty getOutputDir();

    /** The files themselves, so the task runs again when one changes. */
    @InputFiles
    @PathSensitive(PathSensitivity.RELATIVE)
    public java.util.List<File> getSources() {
        File from = getFrom().get().getAsFile();
        return getFiles().get().stream().map(f -> new File(from, f)).toList();
    }

    @TaskAction
    public void copy() {
        Path from = getFrom().get().getAsFile().toPath();
        Path out = getOutputDir().get().getAsFile().toPath();
        try {
            deleteTree(out);
            for (String name : getFiles().get()) {
                Path source = from.resolve(name);
                if (!Files.isRegularFile(source)) throw new GradleException("shared source " + source + " is gone");
                Path target = out.resolve(name);
                Files.createDirectories(target.getParent());
                Files.copy(source, target, StandardCopyOption.REPLACE_EXISTING);
            }
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** Deletes {@code dir} and everything in it (nothing when it is not there). */
    static void deleteTree(Path dir) {
        if (!Files.exists(dir)) return;
        try (Stream<Path> all = Files.walk(dir)) {
            for (Path p : all.sorted(Comparator.reverseOrder()).toList()) Files.delete(p);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }
}
