package procraft.build;

import org.gradle.api.Plugin;
import org.gradle.api.Project;

/**
 * Applied by Pocket's modules to build with this package's tasks ({@link CargoNdkBuild},
 * {@link UniffiBindgen}, {@link SharedSources}) and {@link AppVersion}: applying it puts them on the
 * build script's classpath. It changes nothing in the project itself.
 */
public final class PocketBuildPlugin implements Plugin<Project> {
    @Override
    public void apply(Project project) {}
}
