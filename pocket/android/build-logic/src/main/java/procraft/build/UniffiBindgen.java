package procraft.build;

import java.io.File;
import javax.inject.Inject;
import org.gradle.api.DefaultTask;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.file.RegularFileProperty;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.InputFile;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.PathSensitive;
import org.gradle.api.tasks.PathSensitivity;
import org.gradle.api.tasks.TaskAction;
import org.gradle.process.ExecOperations;

/** Generates the Kotlin bindings from the library cargo built (UniFFI library mode). */
public abstract class UniffiBindgen extends DefaultTask {
    @Inject
    public abstract ExecOperations getExecOperations();

    @Input
    public abstract Property<String> getCargo();

    @Input
    public abstract Property<String> getWorkspaceDir();

    @InputFile
    @PathSensitive(PathSensitivity.NONE)
    public abstract RegularFileProperty getLibrary();

    @OutputDirectory
    public abstract DirectoryProperty getOutputDir();

    @TaskAction
    public void generate() {
        File out = getOutputDir().get().getAsFile();
        SharedSources.deleteTree(out.toPath());
        out.mkdirs();
        getExecOperations().exec(spec -> {
            spec.setWorkingDir(getWorkspaceDir().get());
            spec.commandLine(
                getCargo().get(), "run", "--quiet", "--locked", "-p", "procraft-bindgen", "--",
                "generate", getLibrary().get().getAsFile().getAbsolutePath(), "--language", "kotlin", "--out-dir", out.getAbsolutePath(), "--no-format");
        });
    }
}
