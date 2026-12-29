The `.tsv` files in `extra/` are Crate's own, machine-written, and under Crate's MIT/Apache-2.0 licence.

The other translations are not covered by Crate's MIT/Apache-2.0 license.

- They come from Kate (`po/`) and from the KDE Frameworks files that ship with Kate: KConfigWidgets, KXmlGui,
  KTextEditor, KTextWidgets and KParts. Each file states "the same license as" its package. Kate accepts
  contributions under LGPL-2.0-or-later or MIT, and the Frameworks code is mostly LGPL. The LGPL text is in
  `LGPL-2.0-or-later.txt`.
- Translators and copyright notices are in `CREDITS.txt`. Ship these three files with any release.
- Changes: keyboard accelerators were removed, "…" became "...", "Kate" became "Crate", and `%1` became `{}`.
- Not used, because their code is partly or fully GPL: KIO, Konsole and several Kate add-ons.
- Four phrases ("Welcome to Crate", "Recent Documents and Projects", "No recent documents or projects" and
  "No saved sessions") are in Kate's LGPL/MIT-licensed translation files, but the code that shows them in Kate is
  GPL-2.0-or-later. To avoid any doubt, remove them from `tools/import_translations.py` and `es.tsv`.
- `es.tsv` is kept by hand: Kate's wording where it exists, and Crate's own for the rest.

To rebuild the files, see `tools/import_translations.py`.
