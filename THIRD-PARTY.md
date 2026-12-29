# Third-party work in Crate

Crate's own code is under your choice of the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE). The parts below belong to other people and keep their own terms.
A built copy of Crate contains all of them, so it is distributed under all of these terms together.

| Part | Where | From | Licence |
|---|---|---|---|
| Fuzzy matcher | `crates/crate-core/src/fuzzy.rs` | Kate's `kfts_fuzzy_match.h`, by Forrest Smith and Waqar Ahmed | [LGPL-2.0-or-later](LICENSES/LGPL-2.0-or-later.txt) |
| Command-line paths | `crates/crate-core/src/urlinfo.rs` | Kate's `urlinfo.h`, by Milian Wolff | [LGPL-2.0-or-later](LICENSES/LGPL-2.0-or-later.txt) |
| Parity tests | `crates/crate-core/tests/parity_tests.rs` | Kate's autotests | [LGPL-2.0-or-later](LICENSES/LGPL-2.0-or-later.txt) |
| Interface icons | `crates/crate-app/assets/icons/{16,22,32,48}/` | [Breeze Icons](https://invent.kde.org/frameworks/breeze-icons), KDE Visual Design Group | [LGPL-3.0-or-later](LICENSES/LGPL-3.0-or-later.txt) (with the [GPL-3.0](LICENSES/GPL-3.0.txt) it builds on) |
| Git icon | `crates/crate-app/assets/icons/any/git.svg` | The Git logo by Jason Long, as shipped in Kate | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), cropped |
| Translations | `crates/crate-app/assets/i18n/` (not `extra/`) | Kate and KDE Frameworks translators | [LGPL-2.0-or-later](LICENSES/LGPL-2.0-or-later.txt); details and [credits](crates/crate-app/assets/i18n/CREDITS.txt) in [its own note](crates/crate-app/assets/i18n/LICENSE.md) |
| `iced_tiny_skia`, `iced_winit` (patched) | `vendor/` | [iced](https://github.com/iced-rs/iced), Héctor Ramón and contributors | MIT |
| `cosmic-text` (patched) | `vendor/cosmic-text/` | [cosmic-text](https://github.com/pop-os/cosmic-text), System76 | MIT or Apache-2.0 |

Other Rust crates are downloaded by Cargo and are listed, with their versions, in `Cargo.lock`.

## The application icon

`assets/icons/crate.png` and the files made from it are a recoloured variation on **Kate's logo**, whose design
is credited to [Tyson Tan](https://www.tysontan.com/). It is **not** covered by Crate's MIT/Apache licence, and
the Kate logo belongs to its authors and to the KDE project. Replace it before reusing Crate under another name.

## Names

Crate is an independent project. It is not made, endorsed or supported by KDE or the Kate developers.
"Kate" and "KDE" are names of their respective owners. Colour values follow KDE's Breeze themes.
