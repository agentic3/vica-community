# VICA · Quellen und Lizenzen Dritter

Die [MIT-Lizenz](LICENSE) gilt für den eigenen Quellcode, die eigenen Texte und die VICA-Grafiken. Für die folgenden Bestandteile gelten die Angaben der jeweiligen Urheber und Projekte.

## Schrift im Einstellungsfenster

VICA verwendet [Inter 4.001](app/dist/inter.woff2), © 2016 [The Inter Project Authors](https://github.com/rsms/inter). Die [SIL Open Font License 1.1](app/licenses/Inter-OFL.txt) enthält den vollständigen Lizenztext und den Urhebervermerk.

## Software und Windows-Installer

[Cargo.toml](app/Cargo.toml) listet die direkten Rust-Abhängigkeiten der App auf, darunter Tauri und seine Plugins. [Cargo.lock](app/Cargo.lock) hält die aufgelösten Versionen fest. Die Version der Tauri-CLI für den Installer steht in [package-lock.json](package-lock.json).

Wer die App oder den Installer weitergibt, prüft die tatsächlich enthaltenen Komponenten und legt die jeweils erforderlichen Lizenztexte und Urhebervermerke bei. Dazu gehören je nach Build die Rust-Bibliotheken, Inter, der WebView2-Lader sowie NSIS und seine Plugins.
