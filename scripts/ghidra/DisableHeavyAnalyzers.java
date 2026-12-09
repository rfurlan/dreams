// Ghidra pre-script: disable decompiler-based analyzers before auto-analysis.
// They are extremely slow on the 40 MB stripped eboot and are not needed to
// recover function boundaries / string xrefs for the pipeline map.
//@category Dreams
import ghidra.app.script.GhidraScript;
import ghidra.framework.options.Options;

public class DisableHeavyAnalyzers extends GhidraScript {
    @Override
    public void run() throws Exception {
        Options opts = currentProgram.getOptions("Analyzers");
        String[] names = {
            "Decompiler Switch Analysis",
            "Decompiler Parameter ID",
            "Decompiler Stack Analysis"
        };
        for (String name : names) {
            try {
                opts.registerOption(name, Boolean.FALSE, null, "disabled for Dreams RE");
            } catch (Exception ignored) {
                // already registered
            }
            opts.setBoolean(name, false);
            println("disabled analyzer: " + name);
        }
    }
}
