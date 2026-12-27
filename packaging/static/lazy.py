#!/usr/bin/env python3
"""Stand-ins for libraries that belong to the user's system: drivers, sound, gamepads.

Usage: lazy.py ARCH NM LIBRARY.so SONAME OUT.c

Each function jumps through a table. At program start the table is filled from the real library.
If that is not installed, every function reports failure, so the program starts anyway.
"""
import subprocess, sys

arch, nm, library, soname, out = sys.argv[1:]
rows = [line.split() for line in subprocess.run([nm, "-D", "--defined-only", library], capture_output=True, text=True, check=True).stdout.splitlines()]
names = sorted({r[2].split("@")[0] for r in rows if len(r) == 3 and r[1] in "TW" and not r[2].startswith(("_init", "_fini"))})
tag = "lazy_" + "".join(c if c.isalnum() else "_" for c in soname)
# ALSA reports errors as negative numbers, the others hand out a null pointer first.
failure = -1 if "asound" in soname else 0
# ALSA looks for its own functions in the whole program.
scope = "RTLD_GLOBAL" if "asound" in soname else "RTLD_LOCAL"
text = ['#include <dlfcn.h>', '#include <stddef.h>', f'static long {tag}_failure(void) {{ return {failure}; }}', f'__attribute__((visibility("hidden"))) void *{tag}_table[{len(names)}];']
for i, name in enumerate(names):
    jump = f"jmp *{tag}_table+{i * 8}(%rip)" if arch == "x86_64" else f"adrp x16, {tag}_table+{i * 8}\\n ldr x16, [x16, :lo12:{tag}_table+{i * 8}]\\n br x16"
    text.append(f'__asm__(".text\\n.globl {name}\\n.type {name}, %function\\n{name}:\\n {jump}\\n.size {name}, .-{name}\\n");')
text.append(f"static const char *const {tag}_names[] = {{{', '.join(chr(34) + n + chr(34) for n in names)}}};")
text.append(f'''__attribute__((constructor(101))) static void {tag}_open(void) {{
    void *lib = dlopen("{soname}", RTLD_LAZY | {scope});
    for (size_t i = 0; i < {len(names)}; i++) {{
        void *f = lib ? dlsym(lib, {tag}_names[i]) : NULL;
        {tag}_table[i] = f ? f : (void *){tag}_failure;
    }}
}}''')
open(out, "w").write("\n".join(text) + "\n")
