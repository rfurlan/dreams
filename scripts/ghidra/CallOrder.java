// Emit call instructions in address order for selected functions.
// Usage: -postScript CallOrder.java <out.csv> <addr> [<addr> ...]
//@category Dreams
import java.io.*;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.InstructionIterator;

public class CallOrder extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length < 2) { printerr("usage: <out.csv> <addr>..."); return; }
        try (PrintWriter pw = new PrintWriter(new FileWriter(args[0]))) {
            pw.println("caller_entry,call_addr,target_entry,target_name");
            for (int i = 1; i < args.length; i++) {
                Address a = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(args[i]);
                Function f = getFunctionAt(a);
                if (f == null) f = getFunctionContaining(a);
                if (f == null) { println("no function at " + args[i]); continue; }
                InstructionIterator it = currentProgram.getListing().getInstructions(f.getBody(), true);
                while (it.hasNext()) {
                    monitor.checkCancelled();
                    Instruction ins = it.next();
                    if (!ins.getFlowType().isCall()) continue;
                    for (Address t : ins.getFlows()) {
                        Function tf = getFunctionAt(t);
                        if (tf == null) tf = getFunctionContaining(t);
                        pw.printf("%s,%s,%s,%s%n", f.getEntryPoint(), ins.getAddress(), t,
                            tf == null ? "" : tf.getName().replace(",", "_"));
                    }
                }
            }
        }
    }
}
