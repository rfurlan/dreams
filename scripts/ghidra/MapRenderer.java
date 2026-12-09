// Ghidra headless script: export renderer-related strings, functions, and call edges.
// Usage: -postScript MapRenderer.java <output_dir>
//@category Dreams
import java.io.*;
import java.util.*;

import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Data;
import ghidra.program.model.listing.DataIterator;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.FunctionIterator;
import ghidra.program.model.listing.FunctionManager;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.model.symbol.Reference;

public class MapRenderer extends GhidraScript {
    private static boolean interesting(String s) {
        return s.startsWith("GfxID_")
            || s.startsWith("src/gfx/")
            || s.startsWith("src/game/")
            || s.contains("Bricker")
            || s.contains("Voxel") || s.contains("voxel")
            || s.contains("GBuffer") || s.contains("Gfx")
            || s.contains("Hull_") || s.contains("LPV")
            || s.contains("ConeTrace") || s.contains("Shadow")
            || s.contains("Brushstroke") || s.contains("brushstroke")
            || s.contains(".pssl") || s.contains("OrbShdr")
            || s.contains("SDF") || s.contains("SignedDistance")
            || s.contains("render") || s.contains("Render")
            || s.contains("shader") || s.contains("Shader")
            || s.contains("compute") || s.contains("Compute");
    }

    private static String esc(String s) {
        if (s == null) return "";
        return s.replace("\\", "\\\\").replace(",", ";").replace("\n", " ").replace("\r", " ");
    }

    private int lastRefs = 0;

    private int emitString(PrintWriter pw, String s, Address a,
            Map<Function, Integer> hits, Map<Function, Set<String>> examples) throws Exception {
        int count = 1;
        lastRefs = 0;
        Reference[] refs = getReferencesTo(a);
        if (refs.length == 0) {
            pw.printf("%s,0x%s,0x0,,,%n", esc(s), a, "");
            return count;
        }
        for (Reference r : refs) {
            Address from = r.getFromAddress();
            Function f = getFunctionContaining(from);
            String fname = f == null ? "" : f.getName();
            String fentry = f == null ? "" : "0x" + f.getEntryPoint();
            pw.printf("%s,0x%s,0x%s,%s,%s,%s%n",
                esc(s), a, from, esc(fname), fentry, r.getReferenceType());
            lastRefs++;
            if (f != null) {
                hits.merge(f, 1, Integer::sum);
                examples.computeIfAbsent(f, k -> new TreeSet<>()).add(s);
            }
        }
        return count;
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        File dir = new File(args.length > 0 ? args[0] : ".");
        if (!dir.exists() && !dir.mkdirs()) throw new IOException("cannot create " + dir);
        File stringsOut = new File(dir, "renderer_strings.csv");
        File funcsOut = new File(dir, "functions.csv");
        File interestingFuncsOut = new File(dir, "renderer_functions.csv");
        File callsOut = new File(dir, "renderer_calls.csv");

        Map<Function, Integer> hits = new HashMap<>();
        Map<Function, Set<String>> examples = new HashMap<>();
        Set<Address> seen = new HashSet<>();
        int stringRows = 0;
        int refRows = 0;

        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(stringsOut)))) {
            pw.println("string,string_addr,ref_addr,function,function_entry,ref_type");

            // Pass 1: strings already defined by Ghidra's analyzers.
            DataIterator it = currentProgram.getListing().getDefinedData(true);
            while (it.hasNext()) {
                monitor.checkCancelled();
                Data d = it.next();
                if (!d.hasStringValue()) continue;
                Object v = d.getValue();
                if (!(v instanceof String)) continue;
                String s = (String) v;
                if (s.length() < 4 || s.length() > 400 || !interesting(s)) continue;
                Address a = d.getAddress();
                if (seen.add(a)) {
                    stringRows += emitString(pw, s, a, hits, examples);
                    refRows += lastRefs;
                }
            }

            // Pass 2: raw ASCII scan. The unselfed ELF has program headers but no
            // section headers, so some string blobs may not be defined as data.
            for (MemoryBlock block : currentProgram.getMemory().getBlocks()) {
                if (!block.isInitialized()) continue;
                long size = block.getSize();
                if (size <= 0 || size > 256L * 1024 * 1024) continue;
                byte[] buf = new byte[1024 * 1024];
                long off = 0;
                while (off < size) {
                    monitor.checkCancelled();
                    int n = (int) Math.min(buf.length, size - off);
                    block.getBytes(block.getStart().add(off), buf, 0, n);
                    int i = 0;
                    while (i < n) {
                        int c = buf[i] & 0xff;
                        if (c < 0x20 || c >= 0x7f) { i++; continue; }
                        int start = i;
                        while (i < n) {
                            c = buf[i] & 0xff;
                            if (c < 0x20 || c >= 0x7f) break;
                            i++;
                        }
                        int len = i - start;
                        if (len >= 4 && len <= 400) {
                            String s = new String(buf, start, len, java.nio.charset.StandardCharsets.US_ASCII);
                            if (interesting(s)) {
                                Address a = block.getStart().add(off + start);
                                if (seen.add(a)) {
                                    stringRows += emitString(pw, s, a, hits, examples);
                                    refRows += lastRefs;
                                }
                            }
                        }
                    }
                    off += n;
                }
            }
        }

        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(funcsOut)))) {
            pw.println("name,entry,size,external,thunk,called,calling");
            FunctionManager fm = currentProgram.getFunctionManager();
            FunctionIterator it = fm.getFunctions(true);
            while (it.hasNext()) {
                monitor.checkCancelled();
                Function f = it.next();
                long size = f.getBody().getNumAddresses();
                pw.printf("%s,0x%s,%d,%s,%s,%d,%d%n",
                    esc(f.getName()), f.getEntryPoint(), size,
                    f.isExternal(), f.isThunk(),
                    f.getCalledFunctions(monitor).size(),
                    f.getCallingFunctions(monitor).size());
            }
        }

        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(interestingFuncsOut)))) {
            pw.println("name,entry,size,hits,examples");
            for (Function f : hits.keySet()) {
                pw.printf("%s,0x%s,%d,%d,%s%n",
                    esc(f.getName()), f.getEntryPoint(),
                    f.getBody().getNumAddresses(), hits.get(f),
                    esc(String.join(" | ", examples.get(f))));
            }
        }

        try (PrintWriter pw = new PrintWriter(new BufferedWriter(new FileWriter(callsOut)))) {
            pw.println("caller,caller_entry,callee,callee_entry");
            Set<Function> callSeen = new HashSet<>(hits.keySet());
            for (Function f : hits.keySet()) {
                callSeen.addAll(f.getCallingFunctions(monitor));
                callSeen.addAll(f.getCalledFunctions(monitor));
            }
            for (Function f : callSeen) {
                monitor.checkCancelled();
                for (Function g : f.getCalledFunctions(monitor)) {
                    pw.printf("%s,0x%s,%s,0x%s%n",
                        esc(f.getName()), f.getEntryPoint(), esc(g.getName()), g.getEntryPoint());
                }
            }
        }

        println("renderer strings=" + stringRows + " refs=" + refRows
            + " interesting_functions=" + hits.size());
    }
}
