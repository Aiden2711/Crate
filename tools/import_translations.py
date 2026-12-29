"""Rebuild crates/crate-app/assets/i18n from Kate's own translations.

    python tools/import_translations.py "Kate Source Code/kate-master" "<installed Kate>/bin/data/locale"

The first folder is Kate's source (.po files). The second is optional: the compiled KDE library translations
(.mo) that ship with an installed Kate, which hold standard phrases such as "Undo" and "New".
es.tsv is complete and kept by hand, so it is never rewritten; what it lacks is printed.
"""
import ast
import re
import struct
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates/crate-app/assets/i18n"
RIGHT_TO_LEFT = {"ar", "fa", "he", "ug"}

# Crate's phrase -> where Kate has it, best first: (catalog, message) or (catalog, message, context).
W, X, K, T, S, P, F = "kconfigwidgets6", "kxmlgui6", "kate", "ktexteditor6", "katesearch", "kateproject", "katefiletree"
N, L, R = "ktextwidgets6", "lspclient", "kparts6"
SOURCES = {
    "F&ind:": [(T, "F&ind:")],
    "Search...": [(K, "Search..."), (K, "Search…")],
    "File": [(K, "&File"), (X, "&File")],
    "Edit": [(K, "&Edit"), (X, "&Edit")],
    "Selection": [(K, "Sele&ction"), (T, "Selection")],
    "View": [(K, "&View"), (X, "&View")],
    "Go": [(K, "&Go"), (X, "&Go")],
    "Projects": [(P, "&Projects"), (P, "Projects")],
    "LSP Client": [(L, "LSP Client"), (L, "&LSP Client")],
    "Sessions": [(K, "Sess&ions")],
    "Tools": [(K, "&Tools"), (X, "&Tools")],
    "Settings": [(K, "&Settings"), (X, "&Settings")],
    "Help": [(K, "&Help"), (X, "&Help")],
    "New": [(W, "&New"), (T, "&New")],
    "Open...": [(W, "&Open…"), (F, "Open..."), (K, "Open…"), (K, "&Open")],
    "Open Recent": [(W, "Open &Recent")],
    "Clear List": [(W, "Clear List")],
    "Save": [(W, "&Save"), (F, "Save")],
    "Save As...": [(W, "Save &As…"), (K, "Save As"), (F, "Save As")],
    "Save All": [(K, "Sa&ve All")],
    "Close": [(W, "&Close"), (K, "Close")],
    "Close All": [(K, "Clos&e All"), (K, "Close All")],
    "Quit": [(W, "&Quit")],
    "Undo": [(W, "&Undo"), (X, "Undo")],
    "Reuse Word Above": [(T, "Reuse Word Above")],
    "Reuse Word Below": [(T, "Reuse Word Below")],
    "Redo": [(W, "Re&do"), (X, "Redo")],
    "Cut": [(W, "Cu&t")],
    "Copy": [(W, "&Copy")],
    "Paste": [(W, "&Paste")],
    "Select All": [(W, "Select &All"), (K, "Se&lect All")],
    "Deselect": [(W, "Dese&lect")],
    "Find...": [(W, "&Find…"), (N, "&Find")],
    "Find Next": [(W, "Find &Next"), (N, "Find Next")],
    "Find Previous": [(W, "Find Pre&vious")],
    "Replace...": [(W, "&Replace…"), (N, "&Replace")],
    "Replace": [(T, "&Replace"), (N, "Replace"), (S, "Replace")],
    "Replace All": [(T, "Replace &All"), (T, "R&eplace All")],
    "Find:": [(T, "F&ind:"), (N, "&Find")],
    "Replace:": [(T, "Rep&lace:"), (N, "Replace")],
    "Match case": [(S, "Match case")],
    "Regular expression": [(T, "Regular expression"), (N, "Regular e&xpression")],
    "Search in Files": [(S, "Find in Files")],
    "Split Vertical": [(K, "Split Ve&rtical")],
    "Split Horizontal": [(K, "Split &Horizontal")],
    "Close Current View": [(K, "Cl&ose Current View")],
    "Tool Views": [(K, "Tool &Views")],
    "Documents": [(K, "Documents"), (F, "Documents")],
    "Project": [(P, "Project")],
    "Symbol Outline": [(L, "Symbol Outline")],
    "Output": [(K, "Output")],
    "Diagnostics": [(K, "Diagnostics")],
    "Search": [(S, "Search"), (P, "Search")],
    "Enlarge Font": [(T, "Enlarge Font")],
    "Shrink Font": [(T, "Shrink Font")],
    "Quick Open": [(K, "&Quick Open")],
    "Go to Line...": [(W, "&Go to Line…")],
    "Previous Tab": [(K, "&Previous Tab"), (K, "Previous tab")],
    "Next Tab": [(K, "&Next Tab"), (K, "Next tab")],
    "Back": [(W, "&Back", "go back"), (P, "Back")],
    "Forward": [(W, "&Forward", "go forward")],
    "Bookmarks": [(T, "&Bookmarks"), (X, "&Bookmarks")],
    "Toggle Bookmark": [(T, "Toggle &Bookmark")],
    "Open Folder...": [(K, "Open Folder..."), (P, "Open &Folder...")],
    "Reload": [(K, "&Reload"), (T, "Reloa&d")],
    "New Session": [(K, "New Session")],
    "Save Session As...": [(K, "Save Session &As...")],
    "Manage Sessions...": [(K, "Manage Sessions..."), (K, "&Manage Sessions..."), (K, "Manage Sessions")],
    "Vi Input Mode": [(T, "Vi Input Mode")],
    "Show Statusbar": [(W, "Show St&atusbar")],
    "Show Scrollbar Mini-Map": [(T, "Show Scrollbar Mini-Map")],
    "Plugins": [(K, "Plugins")],
    "Welcome Page": [(K, "Welcome Page")],
    "Welcome": [(K, "Welcome")],
    "Welcome to Crate": [(K, "Welcome to %1")],
    "Crate - Advanced Text Editor": [(K, "Kate - Advanced Text Editor")],
    "New File": [(K, "New File"), (P, "New File")],
    "Open File...": [(K, "Open File..."), (K, "Open File")],
    "Recent Documents and Projects": [(K, "Recent Documents and Projects")],
    "No recent documents or projects": [(K, "No recent documents or projects")],
    "Saved Sessions": [(K, "Saved Sessions")],
    "No saved sessions": [(K, "No saved sessions")],
    "Visit homepage": [(K, "Visit homepage")],
    "Get involved": [(K, "Get involved")],
    "Read handbook": [(K, "Read handbook")],
    "Show the welcome page for new windows": [(K, "Show welcome page for new window")],
    "Untitled": [(T, "Untitled"), (R, "Untitled")],
    "Line": [(P, "Line"), (K, "line")],
    "Column": [(K, "column")],
    "Modified": [(K, "Modified"), (P, "Modified")],
    "Terminal": [("katekonsoleplugin", "Terminal")],
    "Clear": [(S, "Clear"), (W, "C&lear")],
    "Stop": [(S, "Stop"), (N, "Stop", "@action:button Stop find & replace")],
    "Search text": [(T, "Text to search for"), (N, "&Text to find:")],
    "Replacement text": [(T, "Text to replace with"), (N, "Replace&ment text:")],
    "Unknown command: :{}": [(T, 'No such command: "%1"')],
    'The document "{}" has been modified. Do you want to save your changes or discard them?': [
        (K, 'The document "%1" has been modified. Do you want to save your changes or discard them?'),
    ],
    "Close Document": [(K, "Close Document"), (R, "Close Document")],
    "Discard": [(P, "Discard"), (T, "Discard")],
    "Cancel": [(P, "Cancel")],
}

# Phrases that Kate has word for word; "{}" stands for its "%1". The catalogs are tried in this order.
SAME = """
New Window|Open With|Save As with Encoding...|Save Copy As...|Reload All|Print/Export|Close Other|Close Orphaned|Close Window
File Actions|Copy as HTML|Copy File Location|Paste From File|Swap with Clipboard Contents|Clipboard History Paste|Input Modes
Overwrite Mode|Read Only Mode|Find Variants|Find in Files|Find in Files Variants|Block Selection Mode|Toggle Comment|Join Lines
Capitalization|Clean Indentation|Convert Indentation to Spaces|Convert Indentation to Tabs|Format Indentation|Align On...
Apply Word Wrap|Add Caret above Cursor|Add Caret below Cursor|Add Cursors to Line Ends|Find and Select Next Occurrence
Find and Select All Occurrences|Split View|Sidebar Buttons|Focus Toolview|Windows|Reset Font Size|Word Wrap|Borders|Code Folding
Auto Reload Document|Show Non-Printable Spaces|Full Screen Mode|Force RTL Direction|Last Used Views|Previous Document|Next Document
Show Active Document|Go to Previous Location|Go to Next Location|Go to Previous Editing Location|Go to Next Editing Location
Go to Previous Modified Line|Go to Next Modified Line|Go to Matching Bracket|Select to Matching Bracket|Activate Previous Project
Activate Next Project|Close Project|Close All Projects|Close Orphaned Projects|Project TODOs|Go to Definition|Go to Declaration
Go to Type Definition|Find Implementations|Highlight|Symbol Info|Search and Go to Symbol|Format|Expand Selection|Shrink Selection
Close All Dynamic Reference Tabs|Restart LSP Server|Restart All LSP Servers|More options|Recent Sessions|All Sessions|Save Session
Mode|Highlighting|Indentation|Encoding|Add Byte Order Mark (BOM)|End of Line|Show Terminal Panel|Focus Terminal Panel
Split Terminal Vertically|Split Terminal Horizontally|New Terminal Tab|Pipe to Terminal|Synchronize Terminal with Current Document
Run Current Document|Filter Through Command...|Scripts|Switch to Command Line|Invoke Code Completion|Word Completion|Spelling
External Tools|Diagnostics View|Text to Speech|Application Style|Window Color Scheme|Editor Color Theme|Show Menubar|Toolbars Shown
Show Tabs|Show Path in Titlebar|Show Navigation Bar|Configure Language...|Configure Keyboard Shortcuts...|Configure Toolbars...
Configure {}...|{} Handbook|What's This?|Find Action...|Report Bug...|Donate|About {}|About KDE|Print...|Print Preview
Export as HTML...|Rename...|Delete|Compare|Copy Location|Copy Filename|Open Containing Folder|Properties|Switch to Next Input Mode
Normal|Find Selected|Find Selected Backwards|Go to Next Match|Go to Previous Match|Find in Files (in a New Tab)|Cut Matching Lines
Copy Matching Lines|Uppercase|Lowercase|Capitalize|Previous Split View|Next Split View|Left Split View|Right Split View
Upward Split View|Downward Split View|Move Document to New Vertical Split|Move Document to New Horizontal Split|Toggle Orientation
Close Inactive Views|Hide Inactive Views|Toggle Scroll Synchronization|Move Splitter Left|Move Splitter Right|Move Splitter Up
Move Splitter Down|Show Sidebars|Hide All Tool Views|Show {}|Show {} Button|Focus {}|Dynamic Word Wrap Indicators|Static Word Wrap
Show Static Word Wrap Marker|Show Icon Border|Show Line Numbers|Show Scrollbar Marks|Show Folding Markers|Toggle Current Node
Toggle Contained Nodes|Fold Toplevel Nodes|Unfold Toplevel Nodes|Clear All Bookmarks|Default|Main Toolbar|Hamburger Menu Toolbar
Quick Fix|Next Item|Previous Item|Clear Diagnostics Filter|Show Hover Info|Mode:|Plain text|Whole words|Escape sequences|Find All
Next|Replace Checked|In Open Files|In Current File|In Folder|All|Errors|Warnings|Filter...|Commit|Staged|Untracked|Symbols
Other Application...
"""
SAME = [phrase for phrase in SAME.replace("\n", "|").split("|") if phrase]
CATALOGS = (K, T, W, X, S, P, L, F, "katekonsoleplugin", "katetextfilter", "kateexternaltoolsplugin", "tabswitcherplugin",
            "ktexteditorpreviewplugin", "kcolorscheme6", N, R, "kio6")
# Names of keys, from Qt's own translations.
KEYS = ["Ctrl", "Shift", "Alt", "Tab", "Ins", "Space", "Left", "Right", "Up", "Down"]
SCHEMES = ["BreezeClassic", "BreezeDark", "BreezeLight"]


def plain(message):
    return re.sub(r"&(?=\S)", "", message).replace("…", "...").replace("%1", "{}")


def read_qm(path):
    """Key names in a compiled Qt catalog, which finds a message by the hash of its source."""
    data, at, parts = path.read_bytes(), 16, {}
    while at + 5 <= len(data):
        tag, size = struct.unpack_from(">BI", data, at)
        parts[tag] = data[at + 5 : at + 5 + size]
        at += 5 + size
    hashes, messages = parts.get(0x42, b""), parts.get(0x69, b"")
    offsets = {}
    for i in range(0, len(hashes), 8):
        value, offset = struct.unpack_from(">2I", hashes, i)
        offsets.setdefault(value, []).append(offset)
    found = {}
    for key in KEYS:
        value = 0
        for byte in key.encode():
            value = ((value << 4) + byte) & 0xFFFFFFFF
            if high := value & 0xF0000000:
                value ^= high >> 24
            value &= ~high & 0xFFFFFFFF
        for at in offsets.get(value or 1, []):
            fields = {}
            while messages[at] != 1:
                tag = messages[at]
                size = struct.unpack_from(">I", messages, at + 1)[0]
                fields[tag] = b"" if size == 0xFFFFFFFF else messages[at + 5 : at + 5 + size]
                at += 5 + (0 if size == 0xFFFFFFFF else size)
            if fields.get(7, b"QShortcut").rstrip(b"\0") == b"QShortcut" and fields.get(3):
                found[key] = fields[3].decode("utf-16-be")
    return found


def scheme_names(folder):
    names = {}
    for scheme in SCHEMES:
        text = (folder / f"{scheme}.colors").read_text(encoding="utf-8")
        english = re.search(r"^Name=(.*)$", text, re.M)[1].strip()
        for lang, name in re.findall(r"^Name\[(.+?)\]=(.*)$", text, re.M):
            names.setdefault(lang, {})[english] = name.strip()
    return names



def read_po(path):
    text = path.read_text(encoding="utf-8")
    header = [line for line in text.split('msgid ""', 1)[0].splitlines() if line.startswith("#") and not line.startswith("#,")]
    messages = {}
    for block in re.split(r"\n\s*\n", text):
        fields, current = {}, None
        if re.search(r"^#,.*\bfuzzy\b", block, re.M):
            continue
        for line in block.split("\n"):  # not splitlines, which also splits inside a text
            if match := re.match(r'(msgctxt|msgid|msgstr)\s+(".*")$', line):
                current = match[1]
                fields[current] = ast.literal_eval(match[2])
            elif line.startswith('"') and current:
                fields[current] += ast.literal_eval(line)
            else:
                current = None
        if fields.get("msgid") and fields.get("msgstr"):
            messages[fields["msgid"], fields.get("msgctxt")] = fields["msgstr"]
    return header, messages


def read_mo(path):
    data = path.read_bytes()
    order = "<" if data[:4] == b"\xde\x12\x04\x95" else ">"
    count, ids, texts = struct.unpack(order + "3I", data[8:20])
    header, messages = [], {}
    for i in range(count):
        size, at = struct.unpack_from(order + "2I", data, ids + 8 * i)
        message = data[at : at + size].decode("utf-8")
        size, at = struct.unpack_from(order + "2I", data, texts + 8 * i)
        text = data[at : at + size].decode("utf-8")
        if not message:
            header = [f"# {line}" for line in text.splitlines() if line.startswith(("Last-Translator", "Language-Team"))]
        elif "\0" not in message and text:
            context, _, message = message.rpartition("\4")
            messages[message, context or None] = text
    return header, messages


def adapt(phrase, message, text):
    """Fit Kate's wording to Crate's phrase, or None when it cannot be done safely."""
    text = re.sub(r"\s*\(&.\)", "", text)  # accelerators such as "ファイル(&F)"
    text = re.sub(r"&(?=\S)", "", text).strip().replace("…", "...")
    # A shortcut letter left after a non-Latin word, as in "പുതിയത് n" or "बदलू (R)".
    text = re.sub(r"(?<=[^\x00-\u024f\s])(\s+\(?[A-Za-z]\)?|\([A-Za-z]\))(?=\s*(:|\.\.\.)?$)", "", text)
    if phrase == "Crate - Advanced Text Editor":
        if "Kate" not in text:
            return None
        text = text.replace("Kate", "Crate", 1)
    if phrase == "Welcome to Crate":
        text = text.replace("%1", "Crate")
    if "{}" in phrase:
        if text.count("%1") != 1:
            return None
        text = text.replace("%1", "{}")
    if phrase == "Unknown command: :{}":
        text = text.replace("{}", ":{}")
    for ending in ("...", ":"):
        if phrase.endswith(ending) and not message.replace("…", "...").endswith(ending):
            text = text.rstrip(".:：") + ending
        elif not phrase.endswith(ending) and message.endswith(ending):
            text = text.rstrip(ending + "：").rstrip()
    if phrase[0].isupper() and message[0].islower():
        text = text[0].title() + text[1:]
    if not text or "%" in text or "<" in text or "\t" in text or "\n" in text:
        return None
    return text


def main():
    source, installed = Path(sys.argv[1]) / "po", Path(sys.argv[2]) if len(sys.argv) > 2 else None
    credits, table = [], []
    schemes = scheme_names(installed.parent / "color-schemes") if installed else {}
    for folder in sorted(source.iterdir(), key=lambda f: f.name):
        lang = folder.name
        if lang in RIGHT_TO_LEFT:
            continue
        catalogs = {}
        for name in sorted({s[0] for options in SOURCES.values() for s in options} | set(CATALOGS)):
            found = []
            if (po := folder / f"{name}.po").exists():
                found.append(read_po(po))
            if installed and (mo := installed / lang / "LC_MESSAGES" / f"{name}.mo").exists():
                found.append(read_mo(mo))
            catalogs[name] = found
        phrases, used = {}, {}
        for phrase, options in SOURCES.items():
            for name, message, *context in options:
                for kind, (header, messages) in enumerate(catalogs[name]):
                    text = messages.get((message, context[0] if context else None))
                    text = text and adapt(phrase, message, text)
                    if text and phrase not in phrases:
                        phrases[phrase] = text
                        used[f"{name} ({kind + 1})"] = header
        for name in CATALOGS:
            for kind, (header, messages) in enumerate(catalogs[name]):
                by_text = {}
                for (message, _), text in messages.items():
                    by_text.setdefault(plain(message), (message, text))
                for phrase in SAME:
                    text = phrase in by_text and adapt(phrase, *by_text[phrase])
                    if text and phrase not in phrases:
                        phrases[phrase] = text
                        used[f"{name} ({kind + 1})"] = header
        if installed and phrases:
            if (qm := installed.parent.parent / f"translations/qtbase_{lang}.qm").exists():
                phrases.update(read_qm(qm))
            phrases.update(schemes.get(lang, {}))
        if not phrases:
            print(f"{lang}: nothing translated")
            continue
        credits.append(f"## {lang}\n")
        for name in sorted(used):
            credits += [f"{name.split(' ')[0]}:", *(line.rstrip() for line in used[name] if line.strip("# ")), ""]
        if lang == "es":
            known = (OUT / "es.tsv").read_text(encoding="utf-8")
            missing = [phrase for phrase in SAME + KEYS if not re.search(rf"^{re.escape(phrase)}\t", known, re.M)]
            fresh = {phrase: text for phrase, text in phrases.items() if not re.search(rf"^{re.escape(phrase)}\t", known, re.M)}
            for phrase, text in fresh.items():
                print(f"add to es.tsv: {phrase}\t{text}")
            print("es has no text for:", [phrase for phrase in missing if phrase not in fresh])
            continue
        same = sum(phrase == text for phrase, text in phrases.items())
        table.append((lang, len(phrases), same))
        body = "".join(f"{phrase}\t{text}\n" for phrase, text in phrases.items())
        (OUT / f"{lang}.tsv").write_text(body, encoding="utf-8", newline="\n")
    (OUT / "CREDITS.txt").write_text(
        "Translators and notices, copied from the Kate and KDE Frameworks files these translations come from.\n\n"
        + "\n".join(credits),
        encoding="utf-8",
        newline="\n",
    )
    codes = sorted([lang for lang, _, _ in table] + ["es"])
    # extra/ holds Crate's own translations of what Kate does not have. They are kept by hand.
    def extra(code):
        return f'include_str!("../assets/i18n/extra/{code}.tsv")' if (OUT / f"extra/{code}.tsv").exists() else '""'

    rows = "".join(f'    ("{c}", include_str!("../assets/i18n/{c}.tsv"), {extra(c)}),\n' for c in codes)
    (OUT.parent.parent / "src/languages.rs").write_text(
        "//! Generated by tools/import_translations.py.\n\n"
        f"pub const LANGUAGES: [(&str, &str, &str); {len(codes)}] = [\n{rows}];\n",
        encoding="utf-8",
        newline="\n",
    )
    print(f"{len(codes)} languages, {len(SOURCES) + len(SAME)} phrases each at most")
    print(" ".join(f"{lang}:{n}" for lang, n, _ in sorted(table, key=lambda row: -row[1])))


main()
