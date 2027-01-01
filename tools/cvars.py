"""Builds assets/cvars.txt, the game's variables and commands for the config editor.

Everything comes from the source code of Quake Zero
(https://github.com/foressssst/quakezero): the help texts of
code/qcommon/cvar_help.c and cmd_help.c (the ones the game's console shows),
the help set elsewhere with Cvar_SetHelp, Cmd_SetHelp and Cvar_SetDescription,
the defaults, flags and ranges of every Cvar_Get and of the cvar tables of
cgame, game and ui, and the names of every command. It takes the newest
version, previews too, by its tag: what is written after it is in no game yet.
The source is cloned into a temporary folder (git needed), or give it a
checkout with --source, which is read as it stands.

The file is UTF-8 text: comments ("#"), among them "# Version: " with the
game's version the source is of, then one entry a line, fields separated by
tabs:
    kind  name  default  min  max  flags  help
kind is "v" for a variable or "c" for a command; min and max are empty when
the source sets no range; flags are letters: a archived (written to the
config), l latched (takes effect after a restart), c cheat, r read-only,
i set at start only, u user info, s server info. A name ending in "#" stands
for a family: "server#" is server1, server2 and so on. In help, "\\n" is a
line break, and bytes 1 to 4 mark a variable name, a command name, a value
and the end of such a mark (the game's S_COLOR_CVAR, CMD, VAL and HELP).
"""

import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "cvars.txt"
REPO = "https://github.com/foressssst/quakezero.git"

# The game's colour marks, kept as bytes 1-4 for the launcher to style.
MARKS = {"S_COLOR_CVAR": "\x01", "S_COLOR_CMD": "\x02", "S_COLOR_VAL": "\x03", "S_COLOR_HELP": "\x04"}
FLAGS = {
    "CVAR_ARCHIVE": "a",
    "CVAR_LATCH": "l",
    "CVAR_CHEAT": "c",
    "CVAR_ROM": "r",
    "CVAR_INIT": "i",
    "CVAR_USERINFO": "u",
    "CVAR_SERVERINFO": "s",
}

TOKEN = re.compile(
    r"""
    (?P<string>"(?:\\.|[^"\\\n])*")
  | (?P<char>'(?:\\.|[^'\\\n])+')
  | (?P<number>-?\d+(?:\.\d*)?(?:[eE][-+]?\d+)?[fFuUlL]*|-?\.\d+[fF]?)
  | (?P<ident>[A-Za-z_]\w*)
  | (?P<punct>->|[{}()\[\],;&|=.*+\-/<>!?:~^%])
  | (?P<space>\s+)
  | (?P<other>.)
    """,
    re.VERBOSE,
)


def strip_comments(text):
    """C source without comments and preprocessor lines (string literals kept)."""
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if c == '"' or c == "'":
            j = i + 1
            while j < n and text[j] != c:
                j += 2 if text[j] == "\\" else 1
            out.append(text[i : j + 1])
            i = j + 1
        elif text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
        elif text.startswith("/*", i):
            j = text.find("*/", i + 2)
            out.append(" ")
            i = n if j < 0 else j + 2
        elif c == "#" and (i == 0 or text[text.rfind("\n", 0, i) + 1 : i].strip() == ""):
            # A preprocessor line, with its continuations.
            j = i
            while True:
                j = text.find("\n", j)
                if j < 0 or text[j - 1] != "\\":
                    break
                j += 1
            i = n if j < 0 else j
        else:
            out.append(c)
            i += 1
    return "".join(out)


def tokens(text):
    result = []
    for m in TOKEN.finditer(strip_comments(text)):
        kind = m.lastgroup
        if kind != "space":
            result.append((kind, m.group()))
    return result


def unescape(literal):
    body = literal[1:-1]
    simple = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'", "r": ""}
    out, i = [], 0
    while i < len(body):
        c = body[i]
        if c == "\\" and i + 1 < len(body):
            nxt = body[i + 1]
            if nxt == "x":
                m = re.match(r"[0-9a-fA-F]{1,2}", body[i + 2 :])
                out.append(chr(int(m.group(), 16)))
                i += 2 + len(m.group())
                continue
            out.append(simple.get(nxt, nxt))
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


class Strings:
    """Evaluates concatenated string literals with the help files' macros."""

    def __init__(self, toks):
        self.toks = toks

    def value(self, i, macros):
        """The string expression at i, and the index after it; None if it is not one."""
        parts, start = [], i
        while i < len(self.toks):
            kind, text = self.toks[i]
            if kind == "string":
                parts.append(unescape(text))
                i += 1
            elif kind == "ident" and text in MARKS:
                parts.append(MARKS[text])
                i += 1
            elif kind == "ident" and text in macros and self.toks[i + 1 : i + 2] == [("punct", "(")]:
                arg, j = self.value(i + 2, macros)
                if arg is None or self.toks[j] != ("punct", ")"):
                    return None, start
                parts.append(macros[text](arg))
                i = j + 1
            elif kind == "ident" and text == "H_POINTER_OWNER":
                parts.append("Windows")
                i += 1
            else:
                break
        if i == start:
            return None, start
        return "".join(parts), i


HELP_MACROS = {
    "HV": lambda v: MARKS["S_COLOR_VAL"] + "    " + v + " " + MARKS["S_COLOR_HELP"] + "= ",
    "HC": lambda n: MARKS["S_COLOR_CVAR"] + n + MARKS["S_COLOR_HELP"],
    "HELD": lambda w: "holds " + w + " while the bound key is down",
    "RELEASE": lambda c: "releases " + c,
}


def help_table(path, array):
    """The {"name", help} entries of the static array named `array`."""
    toks = tokens(path.read_text(encoding="utf-8", errors="replace"))
    s = Strings(toks)
    start = next(i for i, t in enumerate(toks) if t == ("ident", array))
    entries, i, depth = {}, start, 0
    while i < len(toks):
        t = toks[i]
        if t == ("punct", "{"):
            depth += 1
            if depth == 2 and toks[i + 1][0] == "string" and toks[i + 2] == ("punct", ","):
                name = unescape(toks[i + 1][1])
                text, j = s.value(i + 3, HELP_MACROS)
                if text is not None:
                    entries[name] = text
                    i = j
                    continue
        elif t == ("punct", "}"):
            depth -= 1
            if depth == 0:
                break
        i += 1
    return entries


def name_list(path, array):
    toks = tokens(path.read_text(encoding="utf-8", errors="replace"))
    start = next(i for i, t in enumerate(toks) if t == ("ident", array))
    names, i = [], start
    while toks[i] != ("punct", "{"):
        i += 1
    while toks[i] != ("punct", "}"):
        if toks[i][0] == "string":
            names.append(unescape(toks[i][1]))
        i += 1
    return names


def flag_letters(toks, i):
    """Flags of a C flag expression at i (CVAR_A | CVAR_B), as letters."""
    letters = ""
    while i < len(toks) and toks[i] not in (("punct", ","), ("punct", ")"), ("punct", "}")):
        kind, text = toks[i]
        if kind == "ident" and text in FLAGS and FLAGS[text] not in letters:
            letters += FLAGS[text]
        i += 1
    return letters


def number(tok):
    kind, text = tok
    if kind == "string":
        text = unescape(text)
    elif kind != "number":
        return None
    text = text.rstrip("fFuUlL")
    try:
        value = float(text)
    except ValueError:
        return None
    return str(int(value)) if value == int(value) and abs(value) < 1e9 else text


def scan_source(path, cvars, commands, helps, cmd_helps):
    toks = tokens(path.read_text(encoding="utf-8", errors="replace"))
    s = Strings(toks)
    variables = {}  # C variable -> cvar name, for SetDescription and CheckRange

    def cvar(name, default=None, flags="", lo=None, hi=None, strong=False):
        """Records what a registration says; a range-carrying one (strong)
        outranks a bare Cvar_Get, which may be the dedicated server's."""
        entry = cvars.setdefault(name, {"default": None, "flags": "", "min": None, "max": None, "strong": False})
        if default is not None and (entry["default"] is None or (strong and not entry["strong"])):
            entry["default"] = default
            entry["strong"] = entry["strong"] or strong
        for letter in flags:
            if letter not in entry["flags"]:
                entry["flags"] += letter
        if (lo or hi) and entry["min"] is None and entry["max"] is None:
            entry["min"], entry["max"] = lo, hi
        return entry

    n = len(toks)
    for i, (kind, text) in enumerate(toks):
        if kind != "ident":
            continue
        nxt = toks[i + 1] if i + 1 < n else None
        if text in ("Cvar_Get", "Cvar_GetRange", "Cvar_Register", "trap_Cvar_Register") and nxt == ("punct", "("):
            j = i + 2
            if text in ("Cvar_Register", "trap_Cvar_Register"):
                # Cvar_Register(&vmcvar, "name", "default", flags)
                while j < n and toks[j] != ("punct", ","):
                    j += 1
                j += 1
            if j + 2 < n and toks[j][0] == "string" and toks[j + 1] == ("punct", ","):
                name = unescape(toks[j][1])
                default = unescape(toks[j + 2][1]) if toks[j + 2][0] == "string" else None
                lo = hi = None
                rest = j + 3
                if text == "Cvar_GetRange":
                    # Cvar_GetRange("name", "default", "min", "max", flags)
                    lo, hi = number(toks[j + 4]), number(toks[j + 6])
                    rest = j + 7
                flags = flag_letters(toks, rest + 1) if toks[rest : rest + 1] == [("punct", ",")] else ""
                cvar(name, default, flags, lo, hi, strong=text == "Cvar_GetRange")
                # var = Cvar_Get("name", ...) or var = ri.Cvar_Get(...)
                k = i - 1
                if toks[k] == ("punct", ".") or toks[k] == ("punct", "->"):
                    k -= 2
                if toks[k] == ("punct", "=") and toks[k - 1][0] == "ident":
                    variables[toks[k - 1][1]] = name
        elif text in ("Cvar_SetHelp", "Cmd_SetHelp") and nxt == ("punct", "("):
            if toks[i + 2][0] == "string" and toks[i + 3] == ("punct", ","):
                value, _ = s.value(i + 4, HELP_MACROS)
                if value:
                    (helps if text == "Cvar_SetHelp" else cmd_helps).setdefault(unescape(toks[i + 2][1]), value)
        elif text == "Cvar_SetDescription" and nxt == ("punct", "("):
            j = i + 2
            name = None
            if toks[j][0] == "ident" and toks[j][1] in ("Cvar_Get",) or toks[j : j + 3] == [
                ("ident", "ri"),
                ("punct", "."),
                ("ident", "Cvar_Get"),
            ]:
                while toks[j][0] != "string":
                    j += 1
                name = unescape(toks[j][1])
                depth = 0
                while True:
                    if toks[j] == ("punct", "("):
                        depth += 1
                    elif toks[j] == ("punct", ")"):
                        if depth == 0:
                            break
                        depth -= 1
                    j += 1
                j += 1
            elif toks[j][0] == "ident" and toks[j + 1] == ("punct", ","):
                name = variables.get(toks[j][1])
                j += 1
            if name and toks[j] == ("punct", ","):
                value, _ = s.value(j + 1, HELP_MACROS)
                if value:
                    helps.setdefault(name, value)
        elif text == "Cvar_CheckRange" and nxt == ("punct", "("):
            var = toks[i + 2]
            if var[0] == "ident" and var[1] in variables and toks[i + 3] == ("punct", ","):
                # Only plain numbers: Cvar_CheckRange(var, 0, 1, qtrue)
                if toks[i + 5] == ("punct", ",") and toks[i + 7] == ("punct", ","):
                    lo, hi = number(toks[i + 4]), number(toks[i + 6])
                    if lo is not None and hi is not None:
                        cvar(variables[var[1]], lo=lo, hi=hi)
        elif text in ("Cmd_AddCommand", "trap_AddCommand") and nxt == ("punct", "("):
            if toks[i + 2][0] == "string":
                commands.add(unescape(toks[i + 2][1]))

    # Cvar tables: { &var, "name", "default", FLAGS [, "min", "max"] }
    for i in range(n - 6):
        if toks[i] == ("punct", "{") and toks[i + 1] == ("punct", "&") and toks[i + 2][0] == "ident":
            if toks[i + 3] == ("punct", ",") and toks[i + 4][0] == "string" and toks[i + 5] == ("punct", ","):
                name = unescape(toks[i + 4][1])
                default = unescape(toks[i + 6][1]) if toks[i + 6][0] == "string" else None
                j = i + 7
                flags = flag_letters(toks, j + 1) if toks[j] == ("punct", ",") else ""
                while j < n and toks[j] not in (("punct", "}"),):
                    j += 1
                fields = [t for t in toks[i + 7 : j] if t[0] == "string"]
                lo = hi = None
                if len(fields) >= 2:
                    lo, hi = number(fields[0]), number(fields[1])
                cvar(name, default, flags, lo, hi, strong=True)
        # Console command tables: { "name", function }
        if (
            toks[i] == ("punct", "{")
            and toks[i + 1][0] == "string"
            and toks[i + 2] == ("punct", ",")
            and toks[i + 3][0] == "ident"
            and toks[i + 4] == ("punct", "}")
            and path.name in ("cg_consolecmds.c", "g_svcmds.c", "ui_main.c")
        ):
            commands.add(unescape(toks[i + 1][1]))
    # The console's colours: { "con_colBG", "0B0B0DFF", qtrue, "help" }
    if path.name == "cl_console.c":
        for i in range(n - 7):
            if (
                toks[i] == ("punct", "{")
                and toks[i + 1][0] == "string"
                and unescape(toks[i + 1][1]).startswith("con_col")
                and toks[i + 3][0] == "string"
            ):
                name = unescape(toks[i + 1][1])
                cvar(name, unescape(toks[i + 3][1]), "a")
                value, _ = s.value(i + 7, HELP_MACROS)
                if value:
                    helps.setdefault(name, value)


def field(text):
    return (text or "").replace("\\", "\\\\").replace("\t", " ").replace("\r", "").replace("\n", "\\n")


def newest_tag():
    """The tag of the game's newest version; a preview comes before its release."""
    listed = subprocess.run(
        ["git", "-c", "versionsort.suffix=-", "ls-remote", "--tags", "--refs", "--sort=-v:refname", REPO, "v[0-9]*"],
        check=True, stdout=subprocess.PIPE, text=True,
    ).stdout.split()
    if not listed:
        sys.exit(f"{REPO} has no version tags")
    return listed[1].removeprefix("refs/tags/")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source", type=Path, help="a checkout of the quakezero repository")
    args = parser.parse_args()

    with tempfile.TemporaryDirectory() as temp:
        source = args.source
        if source is None:
            source = Path(temp) / "quakezero"
            subprocess.run(["git", "-c", "advice.detachedHead=false", "clone", "-q", "--depth", "1",
                            "--branch", newest_tag(), REPO, str(source)], check=True)
        code = source / "code"
        if not (code / "qcommon" / "cvar_help.c").is_file():
            sys.exit(f"{source} is not a checkout of quakezero")

        def git(*command):
            done = subprocess.run(["git", "-C", str(source), *command], capture_output=True, text=True)
            return done.stdout.strip()

        revision = git("rev-parse", "--short", "HEAD")
        # The release the source is of, or the last one before it.
        version = git("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*").removeprefix("v")
        if not version:
            sys.exit(f"{source} has no version tags: fetch them (git fetch --tags)")
        if not git("describe", "--tags", "--exact-match", "--match", "v[0-9]*"):
            print(f"warning: {revision} is newer than {version}, the list may hold what that version has not",
                  file=sys.stderr)

        helps = help_table(code / "qcommon" / "cvar_help.c", "cvarHelp")
        cmd_helps = help_table(code / "qcommon" / "cmd_help.c", "cmdHelp")
        named = name_list(code / "qcommon" / "cvar_help.c", "cvarNames")
        cvars, commands = {}, set()
        skip = {"botlib", "tools", "SDL3", "curl", "ffmpeg", "AL", "zlib", "libjpeg-turbo", "libogg",
                "libvorbis", "opus", "opusfile", "asm", "renderergl2", "null"}
        for path in sorted(code.rglob("*.c")):
            if skip.intersection(path.relative_to(code).parts):
                continue
            scan_source(path, cvars, commands, helps, cmd_helps)

    lower_cvars = {name.lower() for name in cvars}
    for name in list(helps) + named:
        if name.lower() not in lower_cvars:
            cvars.setdefault(name, {"default": None, "flags": "", "min": None, "max": None})
            lower_cvars.add(name.lower())
    lower_help = {k.lower(): v for k, v in helps.items()}
    lower_cmd_help = {k.lower(): v for k, v in cmd_helps.items()}
    commands |= set(cmd_helps)
    # A name the game registers both ways (rare) stays a variable.
    commands = {c for c in commands if c.lower() not in lower_cvars and not c.startswith("_")}

    rows = []
    seen = set()
    for name, entry in cvars.items():
        if name.lower() in seen:
            continue
        seen.add(name.lower())
        rows.append(("v", name, entry["default"], entry["min"], entry["max"], entry["flags"], lower_help.get(name.lower())))
    for name in commands:
        if name.lower() in seen:
            continue
        seen.add(name.lower())
        rows.append(("c", name, None, None, None, "", lower_cmd_help.get(name.lower())))
    rows.sort(key=lambda r: r[1].lower())

    lines = [
        f"# Quake Zero's variables and commands, from {REPO} {revision} (GPL-2.0).",
        "# Made by tools/cvars.py; the layout is described there.",
        f"# Version: {version}",
    ]
    lines += ["\t".join(field(x) for x in row) for row in rows]
    OUT.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    variables = sum(1 for r in rows if r[0] == "v")
    described = sum(1 for r in rows if r[6])
    print(f"{OUT.relative_to(ROOT)}: {variables} variables, {len(rows) - variables} commands, "
          f"{described} with help, {OUT.stat().st_size // 1024} KB")


if __name__ == "__main__":
    main()
