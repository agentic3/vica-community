# Bei VICA mitmachen / Contributing to VICA

Deutsch und Englisch sind willkommen. Fragen zur Bedienung gehören in [Q&A](https://github.com/agentic3/vica-community/discussions/categories/q-a), Vorschläge in [Ideas](https://github.com/agentic3/vica-community/discussions/categories/ideas). Markiere hilfreiche Antworten als Lösung, damit andere sie wiederfinden.

Questions and ideas are welcome in German or English. Ask in [Q&A](https://github.com/agentic3/vica-community/discussions/categories/q-a) or share an [idea](https://github.com/agentic3/vica-community/discussions/categories/ideas). Mark the answer that solved your problem.

## Fehler / Bugs

Suche zuerst in den [Issues](https://github.com/agentic3/vica-community/issues). Nenne die VICA- und Windows-Version oder den Browser, die Schritte zum Nachstellen, das erwartete und das tatsächliche Ergebnis. Verwende Beispieldaten. Lass API-Schlüssel, private Aufnahmen und Inhalte der Zwischenablage weg.

Search [existing issues](https://github.com/agentic3/vica-community/issues) first. Include the VICA version, Windows version or browser, steps to reproduce, expected result and actual result. Use sample data. Keep API keys, private recordings and clipboard contents out of reports.

## Pull Requests

1. Erstelle einen Fork und einen Zweig von `main`. Beschränke die Änderung auf ein Thema. / Fork the repository, branch from `main` and keep the change focused.
2. Prüfe die App wie in der [Anleitung](README.md) beschrieben. / Run the Windows tests in the [README](README.md).
   - `cargo test --locked --release --manifest-path app/Cargo.toml` oder / or `npm run test:app`
   - Aufnahme, Tastenkürzel und Zwischenablage ausschließlich in einer isolierten Sitzung testen. / Test capture, hotkeys and clipboard only in an isolated session.
3. Öffne einen Pull Request gegen `main`. Verlinke das passende Issue, beschreibe den Test und nenne offene Punkte. / Open a pull request against `main`. Link the relevant issue and describe what you tested and what remains unchecked.

Beiträge müssen mit den [Lizenzbedingungen](LICENSE) vereinbar sein. Nenne die Herkunft fremder Inhalte. / Contributions must be compatible with the [project license](LICENSE). Include sources for third-party content.
