<picture>
  <source media="(prefers-color-scheme: dark)" srcset="logo/VICA-Drehung-invers.svg">
  <img src="logo/VICA-Drehung.svg" alt="VICA" width="270">
</picture>

# VICA · Virtual Capture Assistant

[Handbuch](app/PROGRAMM.de.md) · [User guide](app/PROGRAM.en.md) · [Fragen / Q&A](https://github.com/agentic3/vica-community/discussions/categories/q-a) · [Issues](https://github.com/agentic3/vica-community/issues) · [MIT](LICENSE)

**Deutsch** · VICA sitzt im Windows-Tray. Drücke **Alt+Q**, ziehe einen Bereich auf, markiere eine Stelle und drücke die Eingabetaste. Das Bild liegt zum Einfügen in der Zwischenablage. Eine Kopie bleibt im Postfach, zusammen mit deinen Videos und Tonaufnahmen.

**English** · VICA runs in the Windows system tray. Press **Alt+Q**, select part of the screen, add an annotation and press Enter. Paste the screenshot from your clipboard or find it later in your inbox alongside your video and audio recordings.

> **3.0.0 · Quellcode / Source code**
>
> Für diese Version ist noch kein offizieller Windows-Installer verfügbar.
> No official Windows installer is available for this version yet. [Code signing policy](SIGNING.md)

| Taste / Shortcut | Deutsch | English |
| --- | --- | --- |
| Alt+1 | Bildschirmbereich kopieren | Capture a region |
| Alt+Q | Markieren oder schwärzen | Annotate or redact |
| Alt+2 | Video aufnehmen | Record video |
| Alt+3 | Systemton und Mikrofon aufnehmen | Record system audio and microphone |
| Alt+W | Postfach öffnen | Open the inbox |
| Alt+A | Text korrigieren, optional | Correct selected text, opt-in |

Die Aufnahmen bleiben lokal. Die optionale Textkorrektur ist anfangs ausgeschaltet. Wenn du sie einrichtest und aufrufst, verarbeitet der gewählte Dienst den markierten Text. Mit Ollama auf deinem Rechner kannst du lokal arbeiten.

Captures stay on your computer. Text correction is off by default. When you enable and use it, your selected provider processes the highlighted text. Choose a local Ollama instance for offline processing.

## Windows-App / Build

Windows 11 x64 · Rust (MSVC) · Visual Studio C++ Build Tools · Windows SDK · WebView2. Video requires a hardware H.264 encoder. See [Entwicklung und Tests](app/README.md).

```powershell
cargo test --locked --release --manifest-path app/Cargo.toml
cargo build --locked --release --manifest-path app/Cargo.toml
```

Die EXE liegt unter `app\target\release\vica.exe`. Beim Start registriert VICA globale Tastenkürzel. Für interaktive Tests eine eigene Windows-Testumgebung mit Beispieldaten verwenden.

The executable is in `app\target\release\vica.exe`. Starting VICA registers global shortcuts. Use an isolated Windows session with sample data for interactive tests.

## Lokaler Installer / Local installer build

Mit Node.js ab 24.12 und PowerShell im Stammverzeichnis ausführen. Das Setup bleibt lokal und ist unsigniert.

Run from the repository root with Node.js 24.12 or later and PowerShell. This creates an unsigned local test installer.

```powershell
npm ci --ignore-scripts --no-fund --no-audit
.\app\scripts\installer-build.ps1 -TauriCli (Resolve-Path .\node_modules\@tauri-apps\cli\tauri.js).Path
```

## Mitmachen / Contribute

- [Fragen und Ideen / Discussions](https://github.com/agentic3/vica-community/discussions)
- [Fehler melden / Report a bug](https://github.com/agentic3/vica-community/issues/new)
- [Fork und Pull Request / Contributing](CONTRIBUTING.md)

## Lizenz / License

Der eigene Code, die Texte und die VICA-Grafiken stehen unter der [MIT-Lizenz](LICENSE). Die Lizenz erteilt keine Markenrechte. Für die Schrift und weitere Drittbestandteile gelten die [jeweiligen Bedingungen](THIRD-PARTY.md).

VICA’s original code, text and artwork are [MIT-licensed](LICENSE). No trademark rights are granted. See [third-party notices](THIRD-PARTY.md) for the font and other third-party materials.
