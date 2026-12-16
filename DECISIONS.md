# Entscheidungen (autonomer Nachtauftrag, 16.12.2026)

Kurz begründete Entscheidungen, die ich ohne Rückfrage getroffen habe.
Ältere Entscheidungen stehen in docs/PLAN.md (Abschnitt 8).

## Ablauf
- Der Auftrag kam automatisch auch bei der Remote-Control-Sitzung auf dem Surface an, die
  parallel auf ihrem lokalen main anfangen wollte. Ich habe sie beendet, damit nicht zwei
  auseinanderlaufende Stände entstehen. Gearbeitet wird in der Cloud-Sitzung, jede Funktion
  einzeln auf origin/main. Falls die Surface-Sitzung bis dahin lokale Commits angelegt hat,
  lässt sich `git merge --ff-only origin/main` dort evtl. nicht direkt ausführen (siehe PROGRESS.md).

## Teil 1: Design
- Alle Designwerte (Radien, Größen, Strichstärke, Animationsdauer, Paletten, Schatten,
  Akzentfarben) stehen zentral in `crates/ink-app/src/theme.rs`.
- Radien: 10 (klein) / 14 (Knöpfe, Tabs) / 18 (Menüs, Leiste) / 24 (Dialoge).
- Symbol-Knöpfe 40 px, Knopf- und Feldhöhe 38 px, alle Symbole mit 1,75 pt Strich.
- Schwebende Werkzeugleiste: abgerundete Fläche mit weichem Schatten über dem „Tisch“.
  Sie liegt trotzdem in einem eigenen Streifen über der Schreibfläche, nicht darüber:
  Der Stift-Capture deckt die Schreibfläche ab und würde Knöpfe darüber unerreichbar machen.
  Umschaltbar unter Einstellungen → Oberfläche (Standard: an).
- Transparenz: schwebende Flächen und Dialoge sind zu 96 % deckend. Echte Hintergrund-
  Unschärfe kann egui nicht; ein eigener Blur-Pass im Renderer wäre teuer und würde das
  Schreiben bremsen, deshalb bewusst weggelassen.
- Akzentfarbe: 7 Vorschläge (Blau Standard, Indigo, Violett, Petrol, Grün, Orange, Rosé)
  plus freie Farbe. Wirkt auf aktive Werkzeuge, Auswahl, Tabs, Lineal, Lasso.
- Tabs: Pillen, aktiver Tab hell mit Schatten, fettem Titel und kurzem Akzent-Strich.
- Animationen 180 ms (Werkzeugwahl, Hover, Tabs, egui-eigene Übergänge). Sie laufen nur in
  der Oberfläche, nie im Schreibpfad; abschaltbar (Einstellungen → Oberfläche).
- Titelleiste: folgt Hell/Dunkel über `ViewportCommand::SetTheme` (Windows-Dunkelmodus der
  Fensterleiste).
- Seiten bleiben in beiden Modi in ihrer Papierfarbe (Export = Bildschirm).

## Nacht, Teil 2 (Funktionen)
- Rechnen/Plotten/Logik/Koordinatensysteme sind Reiter im Dialog „Element einfügen“ statt eigener Werkzeuge; alles wird als normale Striche/Textfelder eingefügt (Lasso, Radierer, Undo, Export ohne Sonderfälle).
- Logik-Rangfolge NICHT > UND > XOR > ODER; Variablen alphabetisch sortiert; KV-Diagramm 1–4 Variablen (Gray-Code).
- Selektiver Radierer und Lasso-Filter unterscheiden Schrift/Textmarker/Text/Bilder; Formen sind normale Striche und lassen sich daher nicht getrennt filtern.
- Pipette färbt bei Lasso-Auswahl die Auswahl um (wie die Farbknöpfe), sonst Stift- bzw. Textfarbe.
- Seitenmarkierungen, Haftnotiz-Hintergrund und Klebeband sind optionale Felder im bestehenden Format v3 (ältere Versionen ignorieren sie) – kein Formatwechsel nötig.
- Klebeband deckt per Antippen auf; der Aufdeck-Zustand wird bewusst nicht gespeichert (jede Sitzung beginnt zugedeckt). Mit dem Lasso-Werkzeug wird nicht aufgedeckt, damit man Bänder verschieben kann.
- ZIP-Sicherung lässt den Ordner der automatischen Backups weg.
- „Platz einfügen“ ist ein dritter Lasso-Modus (statt eigenem Werkzeug): Tippen setzt die Linie, Ziehen verschiebt alle Elemente, die ganz darunter beginnen, nur senkrecht. Der Lasso-Filter gilt auch hier.
- Seiten-Zwischenablage ist app-intern (nicht die System-Zwischenablage) und gilt für alle Tabs; eingefügte Seiten bekommen neue IDs, benötigte Bilder/PDFs werden ins Zieldokument übernommen.
- Inhaltsverzeichnis basiert auf frei vergebenen Seitentiteln (nicht auf Handschrift-Erkennung, die es noch nicht gibt). Der Titel wird beim Verlassen des Feldes oder Schließen des Menüs übernommen, damit nicht jeder Tastendruck ein eigener Rückgängig-Schritt ist.
