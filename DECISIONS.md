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

## Speichern am Ursprungsort (16.12., Lucas Vorgabe)

- Jede Datei wird dort gespeichert, wo sie herkommt (Strg+S und Autosave). Die Endung entscheidet das Format: `.snote` oder `.pdf`.
- PDFs werden **an ihrem Ort bearbeitet** statt als Kopie in den Notizordner importiert („PDF öffnen …“, Hineinziehen, „Öffnen mit“). Das bisherige Einfügen von PDF-Seiten in ein offenes Dokument heißt jetzt „PDF-Seiten einfügen …“.
- PDF beim Speichern: Striche, Text und Bilder werden als normale PDF-Vektorobjekte auf die Seiten geschrieben (sichtbar in Edge/Acrobat). Zusätzlich steckt die komplette Notiz als eingebettete Datei `schreibapp-notizen.snote` in der PDF. Diese Notiz enthält die *unveränderte* Original-PDF als Hintergrund; beim erneuten Öffnen werden die Striche daraus geladen und bleiben bearbeitbar, nichts wird doppelt gezeichnet.
- Bleibt die Seitenfolge 1:1 wie im Original, wird direkt in die Original-PDF geschrieben (Lesezeichen, Links, Formulare bleiben). Wurden Seiten umsortiert, eingefügt oder gelöscht, wird die PDF neu zusammengesetzt (dann ohne Lesezeichen des Originals).
- Frisch geöffnete PDFs bekommen IDs, die aus dem PDF-Inhalt abgeleitet sind, damit der Absturzschutz auch vor dem ersten Speichern greift.
- Sicherheitskopie: Vor dem ersten Überschreiben einer fremden PDF entsteht `Name.original.pdf` im selben Ordner (sichtbar und leicht zu finden; Einstellung „Speichern“, standardmäßig an). Eine vorhandene Kopie wird nie überschrieben.
- Atomar: Temp-Datei `Name.ext.schreibapp-tmp` im selben Ordner, synchronisieren, dann umbenennen.
- Fremde Änderungen: Die App merkt sich Größe und Änderungszeit beim Öffnen und nach jedem eigenen Speichern (auch über Neustarts, in den Einstellungen). Weicht die Datei ab, wird nicht geschrieben, sondern gefragt: „Überschreiben“, „Speichern unter …“ oder „Später“. Eigene, sich überholende Speichervorgänge zählen nicht als Konflikt.
- Fehler: keine Rechte → Dialog mit „Speichern unter …“; Datei/Ordner weg → Dialog mit „Speichern unter …“ (bzw. „Am alten Ort neu anlegen“, wenn nur die Datei fehlt); Datei in anderem Programm gesperrt → Hinweis, alle 15 s automatisch neuer Versuch. In allen Fällen bleiben die Änderungen offen und im Absturz-Journal. Beim Beenden landet ein nicht speicherbares Dokument als „Name (Kopie Datum).ext“ im Standardordner.
- Neue Notizen (Strg+N, „+“) sind Entwürfe im App-Datenordner (`…\data\entwuerfe`) mit Autosave und Absturzschutz; beim ersten Strg+S öffnet sich der Speicherdialog im Standardordner. Schließen eines Entwurfs mit Inhalt fragt „Speichern unter / Verwerfen / Abbrechen“. „+ Neue Notiz“ in der Bibliothek legt die Notiz weiterhin direkt im gerade angezeigten Bibliotheksordner an (der Ordner ist dort bewusst gewählt).
- Dateidialoge starten im zuletzt benutzten Ordner; „Speichern unter“ startet im Ordner der Datei.
- Die Bibliothek zeigt oben „Zuletzt geöffnet“ (bis zu 8 Dateien, auch PDFs außerhalb des Notizordners, nichts wird kopiert). Tabs merken sich den echten Pfad und öffnen nach einem Neustart dieselbe Datei.
- Lange Pfade (> 260 Zeichen, OneDrive) und Umlaute: Die App reicht Pfade nur an Rust-`std::fs` weiter (Windows-Unicode-API, lange Pfade werden dort automatisch unterstützt); pdfium bekommt nie einen Pfad, nur Bytes.

## PDF-Striche kompakt, PDF-Autosave seltener (16.12.)

- PDF-Export und „PDF mit Notizen“ schreiben pro Strich einen vereinfachten Umriss (Toleranz 0,1 pt, bei 600 dpi optisch geprüft). Die App selbst zeichnet weiter mit voller Auflösung, die Notiz in der PDF bleibt verlustfrei.
- PDFs werden beim Schreiben seltener automatisch gespeichert (8 s Leerlauf, max. 120 s), weil jedes Speichern die ganze PDF neu schreibt. Das Journal schützt bis dahin vor Datenverlust.

## Keine Doppelbearbeitung (16.12., Lucas Vorgabe)

- Gleiche Datei: Vergleich über `canonicalize` (löst Kurzpfade, `..`, Verknüpfungen auf), unter Windows ohne `\\?\` und ohne Groß-/Kleinschreibung. Schon offen → zum Tab wechseln.
- Single-Instance: exklusive Sperre auf `instanz.lock` im lokalen Datenordner (`File::try_lock`, hängt am Handle → nach Absturz sofort frei). Übergabe über `127.0.0.1` mit zufälligem Token aus `instanz.json`; kein Netz nach außen. Zweiter Start ruft `AllowSetForegroundWindow`, damit die laufende App nach vorn kommen darf. Notausgang zum Testen: `SCHREIBAPP_MEHRFACH=1`.
- Dateisperre: Lese-Handle mit Share-Modus `FILE_SHARE_READ` pro offenem Tab. Andere Programme dürfen lesen (Edge zeigt die PDF), aber nicht schreiben. Keine Sperrdateien. Für das eigene atomare Ersetzen und für Umbenennen/Verschieben in der Bibliothek wird die Sperre kurz gelöst und danach erneuert.
- Fremde Schreibsperre: Rückfrage „Schreibgeschützt öffnen“ (kein Autosave, Strg+S = Speichern unter) oder „Als Kopie öffnen“ (Entwurf, Strg+S fragt nach dem Ort).

## Öffnen aus dem Explorer (16.12., Lucas Vorgabe)

- Startparameter: alle Pfade (Doppelklick, „Öffnen mit“, mehrere Dateien aufs Programmsymbol gezogen) werden absolut gemacht und geöffnet; läuft die App schon, gehen sie an diese (Single-Instance). Ziehen ins Fenster wie bisher.
- Dateizuordnung nur per Einstellung (Standard aus), nur `HKCU`, ohne Adminrechte, vollständig entfernbar: `.snote` → Schreibapp als Standard, PDF nur unter „Öffnen mit“ und in „Standard-Apps“ (Windows lässt Programme den PDF-Standard nicht selbst setzen; Link zu den Windows-Einstellungen). Liegt die Exe nach einem Build woanders, zieht die App den Pfad beim Start nach.
