// Emit references to asset paths and format markers.
// Usage: -postScript AssetXrefs.java <out.csv>
//@category Dreams
import java.io.*;
import java.util.*;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Data;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Listing;
import ghidra.program.model.symbol.Reference;
import ghidra.program.model.symbol.ReferenceIterator;

public class AssetXrefs extends GhidraScript {
    private static final String[] NEEDLES = {
        "/app0/", ".unimesh", ".gnf", "HSMB", ".shaders", "dd.shaders"
    };

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length != 1) { printerr("usage: <out.csv>"); return; }
        Listing listing = currentProgram.getListing();
        Set<String> seen = new HashSet<>();
        try (PrintWriter pw = new PrintWriter(new FileWriter(args[0]))) {
            pw.println("string,string_addr,ref_addr,function_entry,function_name,ref_type");
            for (Data data : listing.getDefinedData(true)) {
                monitor.checkCancelled();
                Object value = data.getValue();
                if (!(value instanceof String)) continue;
                String text = (String) value;
                if (!matches(text)) continue;
                ReferenceIterator refs = currentProgram.getReferenceManager()
                    .getReferencesTo(data.getAddress());
                boolean emitted = false;
                while (refs.hasNext()) {
                    Reference ref = refs.next();
                    Function f = getFunctionContaining(ref.getFromAddress());
                    String entry = f == null ? "" : f.getEntryPoint().toString();
                    String name = f == null ? "" : f.getName();
                    String key = data.getAddress() + "|" + ref.getFromAddress() + "|" + entry;
                    if (!seen.add(key)) continue;
                    pw.printf("%s,%s,%s,%s,%s,%s%n",
                        csv(text), data.getAddress(), ref.getFromAddress(), entry,
                        csv(name), ref.getReferenceType());
                    emitted = true;
                }
                if (!emitted) {
                    String key = data.getAddress() + "||";
                    if (seen.add(key)) {
                        pw.printf("%s,%s,,,%s%n", csv(text), data.getAddress(), "NO_XREF");
                    }
                }
            }
        }
        println("wrote " + args[0]);
    }

    private boolean matches(String text) {
        for (String needle : NEEDLES) {
            if (text.contains(needle)) return true;
        }
        return false;
    }

    private String csv(String value) {
        if (value.indexOf(',') < 0 && value.indexOf('"') < 0
            && value.indexOf('\n') < 0 && value.indexOf('\r') < 0) {
            return value;
        }
        return "\"" + value.replace("\"", "\"\"") + "\"";
    }
}
