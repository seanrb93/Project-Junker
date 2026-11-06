import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.app.decompiler.*;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.cmd.function.CreateFunctionCmd;
import java.io.*;
import java.util.*;

// args: <seedfile> <outdir>   seedfile lines: hex addresses (one per line)
public class SeedExport extends GhidraScript {
  public void run() throws Exception {
    String[] a = getScriptArgs();
    File out = new File(a[1]); out.mkdirs();
    for (String l : java.nio.file.Files.readAllLines(new File(a[0]).toPath())) {
      l = l.trim(); if (l.isEmpty() || l.startsWith("#")) continue;
      Address ad = toAddr(Long.parseLong(l, 16));
      disassemble(ad);
      createFunction(ad, null);
    }
    analyzeAll(currentProgram);
    DecompInterface di = new DecompInterface(); di.openProgram(currentProgram);
    PrintWriter asm = new PrintWriter(new File(out, "functions.asm.txt"));
    PrintWriter c = new PrintWriter(new File(out, "functions.c.txt"));
    PrintWriter idx = new PrintWriter(new File(out, "functions.idx.txt"));
    for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
      idx.printf("%s %s size=%d%n", f.getEntryPoint(), f.getName(), f.getBody().getNumAddresses());
      asm.printf("; ===== %s %s =====%n", f.getEntryPoint(), f.getName());
      for (Instruction i : currentProgram.getListing().getInstructions(f.getBody(), true))
        asm.printf("%s  %s%n", i.getAddress(), i);
      DecompileResults r = di.decompileFunction(f, 60, monitor);
      c.printf("// ===== %s %s =====%n", f.getEntryPoint(), f.getName());
      if (r.decompileCompleted()) c.println(r.getDecompiledFunction().getC()); else c.println("// decompile failed");
    }
    asm.close(); c.close(); idx.close();
  }
}
