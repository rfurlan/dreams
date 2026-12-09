// Decompile selected functions to C for pipeline mapping.
// Usage: -postScript DecompileAt.java <out_dir> <addr> [<addr> ...]
//@category Dreams
import java.io.*;
import ghidra.app.decompiler.*;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;

public class DecompileAt extends GhidraScript {
    private static final int TIMEOUT_SECONDS = 600;

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length < 2) { printerr("usage: <out_dir> <addr>..."); return; }
        File dir = new File(args[0]);
        if (!dir.exists() && !dir.mkdirs()) throw new IOException("cannot create " + dir);

        DecompInterface ifc = new DecompInterface();
        ifc.openProgram(currentProgram);
        DecompileOptions options = new DecompileOptions();
        options.setMaxPayloadMBytes(256);
        options.setDefaultTimeout(TIMEOUT_SECONDS);
        ifc.setOptions(options);

        for (int i = 1; i < args.length; i++) {
            monitor.checkCancelled();
            Address a = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(args[i]);
            Function f = getFunctionAt(a);
            if (f == null) f = getFunctionContaining(a);
            if (f == null) {
                String message = "no function at " + args[i];
                println(message);
                writeError(dir, args[i], message);
                continue;
            }
            DecompileResults res = ifc.decompileFunction(f, TIMEOUT_SECONDS, monitor);
            if (res == null || !res.decompileCompleted()) {
                String message = "decompile failed at " + args[i] + ": "
                    + (res == null ? "null" : res.getErrorMessage());
                println(message);
                writeError(dir, args[i], message);
                continue;
            }
            File out = new File(dir, "decomp_" + args[i] + ".c");
            try (PrintWriter pw = new PrintWriter(out)) {
                pw.println("// " + f.getName() + " @ " + f.getEntryPoint()
                    + " size=" + f.getBody().getNumAddresses());
                pw.println("// timeout_seconds=" + TIMEOUT_SECONDS
                    + " max_payload_mb=256");
                pw.println(res.getDecompiledFunction().getC());
            }
            println("wrote " + out.getAbsolutePath());
        }
        ifc.dispose();
    }

    private void writeError(File dir, String address, String message) throws IOException {
        File out = new File(dir, "decomp_" + address + ".error.txt");
        try (PrintWriter pw = new PrintWriter(out)) {
            pw.println(message);
        }
    }
}
