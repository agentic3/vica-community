# VICA · Das komplette Programm

Stand: 26.12.2026 · Version 3.0.0 · Herausgeber agentic3 · English: `PROGRAM.en.md`

VICA steht für Virtual Capture Assistant. Slogan: Weniger ist mehr.


## 1. Was VICA ist

VICA ist ein kleines Windows-Programm für Aufnahmen. Es sitzt im Tray neben der Uhr und wartet auf fünf Tasten für Aufnahmen. Eine sechste korrigiert markierten Text, wenn man sie einrichtet.

- Screenshot eines Bereichs
- Screenshot mit Markieren (Pfeile, Text, Schwärzen)
- Video eines Bereichs, mit Systemton und Mikrofon
- Tonaufnahme, Systemton und Mikrofon zusammen
- Postfach: der Ordner, in dem alles landet
- Korrektur von markiertem Text per KI (ab 0.1.9, im Standard aus)

Für Aufnahmen braucht VICA kein Konto und keine Cloud. Alle Dateien bleiben auf dem Rechner. Die einzige Ausnahme ist die Korrektur: Sie nutzt eine KI und schickt den markierten Text an den Anbieter. Sie bleibt aus, bis man sie einrichtet (Abschnitt 8).

Im Leerlauf braucht es 2,5 MB Arbeitsspeicher in einem einzigen Prozess und keine Rechenzeit.

## 2. Die Tasten

| Taste | Aktion | Ergebnis |
|---|---|---|
| Alt+1 | Screenshot | PNG im Postfach, Bild in der Zwischenablage |
| Alt+Q | Screenshot markieren | PNG `…_markiert.png` im Postfach, Bild in der Zwischenablage |
| Alt+2 | Video starten und stoppen | MP4 im Postfach |
| Alt+3 | Tonaufnahme starten und stoppen | M4A im Postfach |
| Alt+W | Postfach öffnen | Explorer zeigt den aktuellen Ordner, die neueste Datei ist markiert |
| Alt+A | Markierten Text korrigieren | Die Markierung ist durch die korrigierte Fassung ersetzt. Nur wenn die Korrektur an ist. |

Das sind die Standardtasten. Jede lässt sich in den Einstellungen ändern (Abschnitt 9). Die fünf Aufnahme-Aktionen stehen auch im Tray-Menü. Die Korrektur steht dort nicht, weil sie eine Markierung im Fenster davor braucht.

## 3. Screenshot (Alt+1)

1. Alt+1 drücken. VICA fotografiert sofort alle Monitore. Das Bild steht still, offene Menüs bleiben also sichtbar.
2. Der Bildschirm wird abgedunkelt. Mit der Maus einen Bereich ziehen.
3. Loslassen. Der Ausschnitt liegt als PNG im Postfach und als Bild in der Zwischenablage.

Esc oder Rechtsklick bricht ab. Rund 0,1 Sekunden nach der Taste steht das Overlay.

## 4. Markieren (Alt+Q)

Wie der Screenshot, nur bleibt das Overlay danach stehen. Unter dem Bereich erscheint eine Palette.

- Sechs Werkzeuge, auch über die Tasten 1 bis 6: Pinsel, Linie, Rechteck, Pfeil, Text, Schwärzen.
- Schwärzen legt ein deckendes dunkles Rechteck über Namen oder Zugangsdaten.
- Sechs Farben: Rot, Gelb, Grün, Blau, Weiß, Schwarz.
- Drei Stärken, auch über das Mausrad. Beim Text ändert das Mausrad die Schriftgröße.
- Rückgängig mit Strg+Z, Wiederholen mit Strg+Y.
- Mit Umschalt rasten Linie und Pfeil auf 45 Grad ein, Rechteck und Schwärzen werden zum Quadrat.
- Beim Text setzt ein Klick die Schreibmarke. Umschalt+Enter macht eine neue Zeile. Esc oder ein Klick daneben übernimmt den Text.
- Enter oder „Fertig“ speichert das Bild ins Postfach und in die Zwischenablage.

VICA merkt sich Werkzeug, Farbe und Stärke bis zum nächsten Mal.

## 5. Video (Alt+2)

1. Alt+2 drücken und einen Bereich ziehen.
2. Countdown 3 · 2 · 1.
3. Die Aufnahme läuft. Ein roter Rahmen zeigt den Bereich. Darunter steht eine Karte mit Zeit, „Verwerfen“ und „Stopp“. Rahmen und Karte sieht nur der Nutzer, im Video fehlen sie.
4. Alt+2 erneut drücken. Die Aufnahme stoppt.
5. VICA fragt: „Mit Ton“ oder „Ohne Ton“. Enter oder Klick wählt mit Ton, Esc ohne. Ohne Antwort nimmt VICA nach 6 Sekunden den Ton dazu.
6. Die MP4 entsteht im Hintergrund und landet im Postfach. Man kann sofort weiterarbeiten.

**Ton im Video:** Systemton (was der Lautsprecher abspielt) und Mikrofon laufen immer mit. Die Frage am Ende entscheidet nur, ob der Ton in die Datei kommt.

**Format:** MP4 mit H.264 und AAC, 30 Bilder pro Sekunde. Die Datei startet beim Abspielen sofort, auch im Browser und in Messengern.

**Videoqualität** (Einstellung):

| Stufe | Höchste Auflösung | Gemessen an einer Bildschirmszene |
|---|---|---|
| Original (Standard) | 3840 × 2160, Bereich 1 : 1 | 3,1 MB pro Minute |
| Full HD | 1920 × 1080 | 1,6 MB pro Minute |
| Kompakt | 1280 × 720 | 6,5 MB pro Minute |

Ein ruhiges Bild bleibt scharf und kostet kaum Platz. Starke Bewegung ist gedeckelt, bei 4K auf rund 60 MB pro Minute. „Kompakt“ ist hier größer als „Original“, weil kleine Schrift nach dem Verkleinern mehr Daten braucht, um lesbar zu bleiben.

## 6. Tonaufnahme (Alt+3)

Alt+3 startet, Alt+3 stoppt. VICA nimmt Systemton und Mikrofon zusammen auf.

- Unten in der Mitte steht eine Karte mit Zeit, zwei Pegeln („System“ und „Mikro“), „Verwerfen“ und „Stopp“.
- Screenshot und Video gehen währenddessen weiter.
- Ergebnis: M4A (AAC, 128 kbit/s, 48 kHz, Stereo) im Postfach.
- Wird VICA während der Aufnahme beendet, sichert es die Tonaufnahme vorher.

**Lautstärke:** Den Systemton nimmt VICA unabhängig vom Lautstärke-Regler von Windows auf. Auch bei leise gestelltem Rechner ist die Aufnahme normal laut.

## 7. Postfach

Das Postfach ist ein normaler Ordner. Standard: `Bilder\Postfach`. Der Ort ist frei wählbar.

VICA legt darin selbst Ordner an. Zur Wahl stehen drei Arten:

| Neuer Ordner je | Aufbau | Beispiel |
|---|---|---|
| Tag (Standard) | `JJJJ-MM\JJJJ-MM-TT` | `2026-12\2026-12-25` |
| Woche | `JJJJ-KWnn` | `2026-KW52` |
| Monat | `JJJJ-MM` | `2026-12` |

Dateinamen tragen Datum, Uhrzeit und Art: `2026-12-25_14-30-05_screenshot.png`. Die Arten heißen `screenshot`, `markiert`, `video` und `audio`.

Alt+W öffnet den aktuellen Ordner. Die neueste Datei ist markiert. Von dort lässt sie sich kopieren, ziehen oder teilen.

Die Aufteilung: Die Zwischenablage ist für das direkte Kopieren, das Postfach für die Sammlung. Screenshots liegen darum zusätzlich in der Zwischenablage, Videos und Ton nicht. Ein Video wird im Hintergrund fertig und soll dabei nichts überschreiben, was man inzwischen kopiert hat.

## 8. Korrektur (Alt+A)

Ab 0.1.9. Im Standard aus.

1. Text in einem Programm markieren.
2. Alt+A drücken. Am Mauszeiger steht eine Karte „Korrigiere …“.
3. VICA ersetzt die Markierung durch die korrigierte Fassung. Die Karte meldet „Korrigiert“.

Was die Taste ausführt, legt ein Dropdown in den Einstellungen fest:

| Arbeitsweise | Was passiert |
|---|---|
| Nur Rechtschreibung (Standard) | Rechtschreibung, Zeichensetzung, Groß- und Kleinschreibung. Grammatik, Wortwahl und Satzbau bleiben. |
| Rechtschreibung und Grammatik | Zusätzlich die Grammatik. Es wird nichts umgeschrieben. |
| Eigener Befehl | Schreibt den Text um: nach einem selbst geschriebenen Befehl oder nach einem Sprachprofil als `.md`-Datei (höchstens 60.000 Zeichen). |

**Einrichten:** Einstellungen, Bereich „Korrektur“, „Korrektur einrichten“. Drei Schritte: Anbieter wählen, API-Schlüssel einfügen, Modell wählen und mit einem Probesatz testen. Danach aktivieren. Zur Wahl stehen Anthropic (Standard, Modell Claude Haiku 5.5), OpenAI, OpenRouter, Ollama auf dem eigenen Rechner (ohne Schlüssel) und ein eigener Dienst, der wie OpenAI angesprochen wird. Anbieter im Netz brauchen einen eigenen API-Schlüssel. Dessen Konto trägt die Kosten, bei Anthropic geschätzt rund 20 Cent je 1.000 Korrekturen. Mit Ollama bleibt der Text auf dem Rechner und kostet nichts.

**Was den Rechner verlässt:** Nur der markierte Text, und nur beim Druck auf die Taste. Ohne Aktivierung sendet VICA nichts, und Alt+A ist nicht angemeldet. Der Schlüssel liegt in der Windows-Anmeldeinformationsverwaltung, nie in einer Datei und nie im Protokoll. Das Protokoll nennt nur Längen, Arbeitsweise und Status, nie den Text.

**Ablauf:** VICA sichert die Zwischenablage, kopiert die Markierung, schickt sie an den Anbieter, setzt die Antwort ein und legt den alten Inhalt der Zwischenablage zurück. Der neue Text landet nicht im Verlauf der Zwischenablage von Windows.

**Schutz:**

- Höchstens 12.000 Zeichen je Markierung, rund drei Seiten. Längeres lehnt VICA ab, es wird nicht gekürzt.
- Weicht die Antwort beim Korrigieren stark in der Länge ab, setzt VICA nichts ein.
- Ist der Text fehlerfrei, bleibt er unverändert. Die Karte meldet „Keine Fehler gefunden“.
- Antwortet der Dienst mit einem Fehler, bleibt der Text, wie er war.
- Terminal-Fenster sind ausgenommen.

## 9. Einstellungen

Das Fenster öffnet über das Tray-Menü oder über einen zweiten Start von VICA. Jede Änderung wirkt sofort, ohne Neustart. Ab 0.1.9 ist es eine dunkle Glas-Karte mit fünf Bereichen: Allgemein, Tasten, Postfach, Video, Korrektur.

| Einstellung | Was sie tut |
|---|---|
| Mit Windows starten | VICA startet beim Anmelden und wartet im Tray. |
| Sprache | Deutsch oder Englisch. Ohne Wahl richtet sich VICA nach der Sprache von Windows. |
| Tasten | Die Tasten ändern, entfernen oder auf Standard zurücksetzen. |
| Postfach | Ort wählen. Neuer Ordner je Tag, Woche oder Monat. |
| Sättigung des Overlays | Wie stark der Bildschirm beim Auswählen abgedunkelt wird (20 bis 85 %, Standard 55 %). |
| Videoqualität | Original, Full HD oder Kompakt. |
| Korrektur | Einrichten, an- und ausschalten, Arbeitsweise wählen, Schlüssel ändern oder entfernen. |

**Sprache (ab 0.1.8):** Tray-Menü, Karten, Palette und Einstellungen gibt es auf Deutsch und Englisch. Ohne Wahl gilt: Ein deutsches Windows ergibt Deutsch, jedes andere Englisch. Umstellen wirkt sofort. Nur eine laufende Ton-Karte behält ihre Sprache bis zum Stopp. Dateinamen im Postfach und das Protokoll bleiben in beiden Sprachen gleich. Der Installer bietet beim Start Deutsch und Englisch an.

**Tasten ändern:** Auf eine Taste klicken, dann die neue Kombination drücken. Esc bricht ab. Entf entfernt die Taste, die Aktion bleibt im Tray-Menü. „Standardtasten“ setzt sie zurück.

Regeln für Tasten:

- Möglich sind Buchstaben, Ziffern, F1 bis F24 und Druck.
- Buchstaben und Ziffern brauchen Alt oder Strg+Umschalt.
- F-Tasten und Druck gehen auch allein.
- Gesperrt sind Alt+F4, die Windows-Taste und Kombinationen, die ein Zeichen schreiben (AltGr+Q ist @).
- Eine Kombination gehört nur zu einer Aktion.
- Hält ein anderes Programm die Kombination, lehnt VICA sie ab. Die alte Taste bleibt.

Die Einstellungen stehen in `%LOCALAPPDATA%\VICA\einstellungen.json`. Das Protokoll steht daneben in `vica.log`.

## 10. Installation und Voraussetzungen

- Windows 11, 64 Bit. Getestet auf Windows 11 25H2.
- Für Videos: eine Grafikkarte mit H.264-Encoder (NVIDIA, AMD oder Intel).
- Installer: `VICA_3.0.0_x64-setup.exe`, rund 3 MB. Er braucht keine Adminrechte und installiert für den angemeldeten Benutzer nach `%LOCALAPPDATA%\VICA\`.
- Die Deinstallation entfernt das Programm. Einstellungen und Protokoll bleiben.
- Einstellungen aus Fassungen vor 3.0.0 übernimmt VICA nicht. Sie lagen in einem anderen Ordner.
- Der lokale Build ist unsigniert. Windows kann beim ersten Start warnen. Es gibt derzeit keinen freigegebenen Installer.
- Es gibt keine Update-Funktion. Eine neue Version installiert man über die alte.

## 11. Technik

**Aufbau:** Eine dünne Tauri-Hülle (Tauri 2.11.5) liefert Tray, Einzelinstanz, globale Tasten, Autostart und das Einstellungsfenster. Alles andere ist natives Rust: Overlays, Aufnahme, Kodierung, Ton.

**Warum so:** Ein Browser-Fenster (WebView2) kostet im Leerlauf über 100 MB. VICA hält deshalb keines offen. Das Einstellungsfenster ist das einzige WebView. Es entsteht beim Öffnen und wird beim Schließen zerstört.

| Baustein | Datei | Aufgabe |
|---|---|---|
| Hülle | `src/main.rs` | Tray, Tasten an- und abmelden, Autostart, Einstellungsfenster |
| Tasten | `src/tasten.rs` | Regeln und Umrechnung der Tastenkombinationen |
| Steuerung | `src/capture/ui.rs` | Abläufe und Overlay-Fenster in einem eigenen Thread |
| Fenster | `src/capture/layered.rs` | Native Overlay-Fenster, aus jeder Aufnahme ausgeschlossen |
| Glas | `src/capture/glass.rs` | Glas-Karten, in Software gezeichnet |
| Screenshot | `src/capture/shot.rs` | Standbild aller Monitore, PNG, Zwischenablage |
| Markieren | `src/capture/markup.rs`, `palette.rs` | Formen und Palette |
| Video | `src/capture/video/` | Bildschirm über die Grafikkarte, Zuschnitt, H.264, MP4 |
| Ton | `src/capture/audio.rs`, `audiorec.rs` | Systemton und Mikrofon, Mischen, AAC |
| Postfach | `src/capture/postfach.rs` | Ordner und Dateinamen |
| Einstellungen | `src/capture/config.rs`, `dist/einstellungen.html` | Speichern, Fenster |
| Sprache | `src/capture/sprache.rs` | Deutsch und Englisch |
| Korrektur | `src/capture/korrektur.rs` | Ablauf, Anfrage über WinHTTP, Ablage des Schlüssels |

**Video-Kette:** Windows.Graphics.Capture liefert das Bild über die Grafikkarte. VICA schneidet dort zu, verkleinert bei Bedarf und kodiert mit dem Hardware-Encoder der Karte, die den Monitor treibt. Der Ton wird nach Zeitstempel einsortiert, Lücken werden mit Stille gefüllt. Am Ende legt VICA Bild und Ton zusammen, ohne das Bild neu zu kodieren.

**Gemessen:**

| Messung | Wert |
|---|---|
| Leerlauf | 2,5 MB privat, ein Prozess, keine Rechenzeit |
| Nach dem Schließen der Einstellungen | 6,6 MB privat, kein weiterer Prozess |
| Nach mehreren Aufnahmen | rund 14 MB privat |
| Overlay nach der Taste | 79 bis 112 ms |
| Zeichenschritt beim Markieren | 0,3 ms im Mittel |
| Last während einer Tonaufnahme | 4,5 % eines Kerns |
| Größe der EXE | rund 11 MB |

## 12. Bauen und testen

```
cd app
cargo build --release
cargo test --release
```

Die EXE liegt danach in `target\release\vica.exe`. Den Installer baut `scripts\installer-build.ps1` über die Tauri-CLI. Einzelheiten stehen in `app\README.md`.

Die Versionen von Tauri, `windows` und `cpal` sind in [Cargo.toml](Cargo.toml) festgelegt.

## 13. Grenzen der Testversion

- Nur an einem Monitor getestet. Mehrere Monitore sind eingebaut, aber ungetestet.
- Ohne Hardware-Encoder für H.264 gibt es kein Video. Ein Ersatz in Software fehlt.
- Ton kommt immer vom Standardgerät. Ein Gerätewechsel während der Aufnahme ist nicht abgefangen.
- In einer Remotedesktop-Sitzung kam kein Systemton an.
- Wer VICA während eines Videos beendet, verliert das Video. Eine Tonaufnahme wird gesichert.
- Formen lassen sich nach dem Zeichnen nicht verschieben, nur rückgängig machen.
- Keine Warnung bei sehr großen Videos.
- Dateinamen im Postfach sind in beiden Sprachen deutsch (`_markiert`), der Ordner heißt weiter `Postfach`.
- Technische Fehlertexte in den Karten bleiben deutsch, auch bei englischer Oberfläche.
- Einen Punkt „wie Windows“ gibt es im Fenster nicht. Wer einmal eine Sprache gewählt hat, bleibt dabei.
- Korrektur: mit einem echten Schlüssel noch nicht erprobt. Geprüft ist sie gegen eine Attrappe des Dienstes. Güte, Dauer und Kosten sind offen.
- Korrektur: Eingesetzt wird reiner Text. Formatierung im markierten Stück geht verloren.
- Korrektur: OpenAI, OpenRouter, Ollama und eigene Dienste sind nur gegen eine Attrappe geprüft, nicht gegen die echten Dienste. In Programmen, die Strg+C oder Strg+V anders belegen, wirkt sie nicht. Word, Outlook und Browser sind ungetestet.
- Der durchsichtige Rand um das Einstellungsfenster nimmt Klicks an.

## 14. Versionen

| Version | Datum | Neu |
|---|---|---|
| 0.1.0 | 18.10.2026 | Tray, Screenshot, Video mit Ton-Frage, Postfach |
| 0.1.1 | 18.10.2026 | Tasten Alt+1, Alt+2, Alt+W, Einstellungen, Autostart |
| 0.1.2 | 19.10.2026 | Glas-Optik, Postfach-Ort wählbar, Löwe als Symbol |
| 0.1.3 | 25.10.2026 | Tonaufnahme mit Alt+3 |
| 0.1.4 | 07.11.2026 | Systemton unabhängig vom Windows-Regler |
| 0.1.5 | 08.11.2026 | Schärfere Videos, Videoqualität einstellbar, erster Installer |
| 0.1.6 | 03.12.2026 | Markieren mit Alt+Q, Ordner je Tag, Woche oder Monat |
| 0.1.7 | 20.12.2026 | Tasten einstellbar |
| 0.1.8 | 25.12.2026 | Sprache Deutsch und Englisch, neuer Name VICA |
| 0.1.9 | 25.12.2026 | Korrektur von markiertem Text mit Alt+A, Einstellungen als Glas-Karte, VA-Zeichen als Symbol |
| 0.1.10 | 25.12.2026 | Anbieter der Korrektur wählbar, VA-Zeichen im Tray |
| 3.0.0 | 26.12.2026 | Programmdatei, Datenordner, Installer und Autostart-Eintrag heißen VICA; Logo im Installer |
