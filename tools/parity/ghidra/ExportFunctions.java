// Parity pass, step 2 (headless Ghidra post-script): every function Ghidra found in the program, as a TSV:
// entry RVA, size in bytes (its body), whether it's a thunk, how many places call it, its name, and its guard name.
//
// Unreal Engine 1 release builds wrap nearly every function in guard(Class::Function) / unguard, which keeps the
// function's own name as a wide string it references (the "History:" of a crash dialog). That names the functions
// the DLLs don't export: the first "Class::Function" string a function's code points at. Release builds keep that
// string in the catch handler instead, so this column is mostly empty; tools/parity/guards.py fills it from the
// MSVC exception tables.
//
// Output: <out dir>/<program>.functions.tsv (out dir = the script's first argument). Private: never committed.
//@category DXRUST
import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import ghidra.program.model.mem.*;
import ghidra.program.model.symbol.*;
import java.io.*;
import java.util.regex.*;

public class ExportFunctions extends GhidraScript {
    static final Pattern GUARD = Pattern.compile("^[A-Za-z_][A-Za-z0-9_]*::~?[A-Za-z_][A-Za-z0-9_]*$");

    /** A UTF-16 string at `a` (up to 96 characters), or null. */
    String wide(Memory mem, Address a) {
        StringBuilder sb = new StringBuilder();
        try {
            for (int i = 0; i < 96; i++) {
                int c = (mem.getByte(a.add(2 * i)) & 0xff) | ((mem.getByte(a.add(2 * i + 1)) & 0xff) << 8);
                if (c == 0) return sb.toString();
                if (c < 0x20 || c > 0x7e) return null;
                sb.append((char) c);
            }
        } catch (Exception e) {
            return null;
        }
        return null;
    }

    @Override
    public void run() throws Exception {
        String out = getScriptArgs().length > 0 ? getScriptArgs()[0] : ".";
        long base = currentProgram.getImageBase().getOffset();
        Memory mem = currentProgram.getMemory();
        Listing listing = currentProgram.getListing();
        File f = new File(out, currentProgram.getName().replace(".dll", "").replace(".exe", "") + ".functions.tsv");
        try (PrintWriter w = new PrintWriter(new FileWriter(f))) {
            w.println("rva\tsize\tthunk\tcallers\tname\tguard");
            FunctionIterator it = currentProgram.getFunctionManager().getFunctions(true);
            while (it.hasNext() && !monitor.isCancelled()) {
                Function fn = it.next();
                long rva = fn.getEntryPoint().getOffset() - base;
                long size = fn.getBody().getNumAddresses();
                int callers = fn.getSymbol().getReferenceCount();
                String guard = "";
                InstructionIterator ins = listing.getInstructions(fn.getBody(), true);
                while (ins.hasNext() && guard.isEmpty()) {
                    Instruction in = ins.next();
                    for (Reference r : in.getReferencesFrom()) {
                        if (!r.getToAddress().isMemoryAddress()) continue;
                        String s = wide(mem, r.getToAddress());
                        if (s != null && GUARD.matcher(s).matches()) {
                            guard = s;
                            break;
                        }
                    }
                }
                w.printf("0x%08x\t%d\t%s\t%d\t%s\t%s%n", rva, size, fn.isThunk() ? "1" : "0", callers, fn.getName(true), guard);
            }
        }
        println("wrote " + f);
    }
}
