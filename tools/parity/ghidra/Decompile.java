// Parity pass, step 3 (headless Ghidra post-script): decompiled C for named functions, to read while writing a
// behaviour spec in our own words. Arguments: <out dir> <name> [name ...]; a name matches the end of a function's
// full name (e.g. "APawn::physWalking"); thunks are followed to their target.
// Output: <out dir>/<Class>__<Function>.c. PRIVATE: decompiled output never enters the repo.
//@category DXRUST
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import java.io.*;

public class Decompile extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] a = getScriptArgs();
        File out = new File(a[0]);
        out.mkdirs();
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
        while (it.hasNext() && !monitor.isCancelled()) {
            Function fn = it.next();
            String full = fn.getName(true);
            for (int i = 1; i < a.length; i++) {
                if (!full.endsWith(a[i])) continue;
                Function body = fn.isThunk() ? fn.getThunkedFunction(true) : fn;
                if (body == null || body.isThunk()) continue;
                DecompileResults r = d.decompileFunction(body, 120, monitor);
                if (r == null || r.getDecompiledFunction() == null) continue;
                String file = a[i].replace("::", "__").replace("~", "dtor_") + ".c";
                try (PrintWriter w = new PrintWriter(new FileWriter(new File(out, file)))) {
                    w.println("// " + full + " @ " + body.getEntryPoint());
                    w.print(r.getDecompiledFunction().getC());
                }
                println("wrote " + file);
            }
        }
        d.dispose();
    }
}
