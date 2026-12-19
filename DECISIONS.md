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

## Kleinere Dateien, volle Qualität (16.12., Lucas Vorgabe)

- Format 4: Strichpunkte spaltenweise als Differenzen (ZigZag-Varint), `f32` bitgenau über eine monotone Ganzzahl-Abbildung. **Toleranz 0** (bitidentisch): Eine Rundung hätte nur ~25 % mehr gebracht, aber eine Toleranz müsste man bei jedem Speichern/Laden beweisen – bitgenau ist einfacher prüfbar und schließt schleichende Veränderungen aus.
- Kompression: Deflate Stufe 9 im Speicher-Thread (blockiert das Schreiben nicht). zstd-19 war nur 4 % kleiner, zehnmal langsamer und bräuchte eine C-Bibliothek.
- Alte Dateien (Format 1–3) werden weiter gelesen (`pages/*.msgpack`); Test mit einer echten Format-3-Datei (`crates/ink-format/tests/fixtures`).
- PDF mit Notizen: Die Original-PDF bleibt Byte für Byte am Dateianfang, die Notizen kommen als PDF-Erweiterung dahinter (eigene Umsetzung mit lopdf; pdfiums `FPDF_INCREMENTAL` schrieb in Tests alle geladenen Objekte neu). Die eingebettete Notiz verweist per `host_len` + SHA-256 auf diesen Anfang statt die PDF ein zweites Mal zu enthalten. Unbeschriftete Seiten bleiben unberührt, Originalinhalte werden nicht neu kodiert. Rückfall (z. B. verschlüsselte PDF): komplette PDF wie bisher.
- Objekt-Streams: bewusst nicht. Sie würden das Original neu schreiben (widerspricht „Originalseiten nicht neu kodieren“); die Inhalte selbst sind bereits Flate-komprimiert.
- Sichtbare Striche im PDF: Koordinaten auf 1/100 pt gerundet (3,5 µm, unter jeder Druckauflösung); die bearbeitbaren Daten in der Notiz bleiben bitgenau.
- Bilder: Die Notiz behält Originaldaten (JPEG/PNG unverändert, gleiche Bilder nur einmal – Assets heißen nach ihrem SHA-256). PDF-Export übernimmt JPEGs ohne Zuschnitt unverändert. Einstellung „Bilder beim PDF-Export verkleinern“ (aus): ~150 dpi, Fotos als JPEG 85 – nur Export.
- Schreibt ein anderes Programm die PDF komplett neu, passt die Prüfsumme nicht: Notizen bleiben sichtbar, die App meldet, dass sie nicht mehr als Striche bearbeitbar sind.

## Seitentaste des Stifts (16.12., Lucas Vorgabe)

- Erkennung über `PEN_FLAG_BARREL` der Pointer-API, nicht über den Windows-Rechtsklick. Im App-Fenster sind die Windows-Rückmeldungen abgeschaltet (`SetWindowFeedbackSetting`: Seitentasten-Kreis, Rechtstipp, Gedrückt-halten; zusätzlich `MicrosoftTabletPenServiceProperty`), damit weder Ring noch Kontextmenü erscheinen.
- Einstellung „Seitentaste“: Lasso (Standard) / Radierer / Textmarker / Aus. Gilt nur für den Strich, der mit gedrückter Taste **aufgesetzt** wurde; Drücken/Loslassen mitten im Strich ändert nichts. Nach dem Absetzen gilt wieder das gewählte Werkzeug – das gewählte Werkzeug in den Einstellungen wird nie verändert (reine Logik in `app/barrel.rs`).
- Radierer-Rückseite hat Vorrang vor der Seitentaste.
- Eine per Seitentaste entstandene Auswahl bleibt bestehen und ist mit jedem Werkzeug bedienbar (Ziehen, Skalieren, Drehen, Farbe, Aktionen in der Werkzeugleiste). Aufsetzen außerhalb hebt sie auf und das Werkzeug arbeitet normal.

## Bildschirmausschnitt (16.12. abends, Lucas Fix A1)

- Der eigene Ausschnitt (App minimieren, GDI-Foto, Vollbild-Auswahl) ist komplett entfernt: Er ließ die App verschwinden. Stattdessen startet der Knopf neben der Sticker-Ablage (und auf Wunsch ein frei belegbares Kürzel „Snipping Tool öffnen“, standardmäßig ohne Belegung, sowie der Eintrag im Langdruck-Menü) das Windows-Snipping-Tool per `explorer.exe ms-screenclip:`. Die App bleibt offen.
- Rückweg wie bisher über die Zwischenablage: Beim Zurückkehren wird ein neues Bild an der sichtbaren Stelle der aktuellen Seite eingefügt (volle Auflösung als PNG-Asset, angezeigt so groß wie auf dem Bildschirm), verschieb-/skalierbar, Strg+Z nimmt es zurück. Einstellung „automatisch einfügen“, Standard an.
- Weil das Snipping Tool die Zwischenablage manchmal erst kurz nach der Rückkehr füllt, sieht die App nach einem eigenen Start bis zu 1,5 s lang nach (alle 100 ms, nur solange sie im Vordergrund ist). Abbrechen im Snipping Tool ändert die Zwischenablage nicht → es passiert nichts.
- Oberer Stiftknopf: Windows-Einstellung (Bluetooth & Geräte → Stift & Windows Ink → Stiftverknüpfungen) auf Snipping Tool stellen; das Einfügen greift dann genauso.

## Finger: scrollen und zoomen (16.12., Lucas Vorgabe)

- Nur der Stift schreibt. Finger gehen durch eine reine Zustandsmaschine (`app/gestures.rs`: Touch-Ereignisse mit ID, Phase, Position, Zeit → Aktionen `Pan`, `Pinch`, `Tap{Finger}`, `LongPress`, `Fling`); die Zeit wird übergeben (egui-Eingabezeit, in Tests frei gesetzt). Angewendet wird sie in `app/touch.rs` – pro Ereignis ändert sich nur die Kamera, nichts wird neu berechnet.
- Ein Finger scrollt erst nach 10 px Bewegung (sonst könnte langes Drücken nicht erkannt werden), dann aber inklusive dieser 10 px, damit der Inhalt unter dem Finger bleibt.
- Schwung: Geschwindigkeit aus den letzten 80 ms, exponentielles Abklingen mit τ = 0,325 s (wie iOS/Android), Stillstand unter 6 pt/s; jedes Frame `request_repaint`, solange er läuft. Neuer Fingerkontakt hält ihn sofort an. Nur nach Ein-Finger-Scrollen, nicht nach Pinch.
- Zwei Finger: Zoom um den Mittelpunkt plus Verschieben, aus den ersten beiden Fingern. egui-eigenes `zoom_delta`/`multi_touch` wird bei aufliegenden Fingern nicht angewendet (kein doppelter Zoom); Mausrad und Touchpad unverändert.
- Gummiband nur senkrecht (Dokumentanfang/-ende): Überziehen mit Widerstand `L·(1 − e^(−d/L))`, höchstens 140 pt; Zurückfedern mit τ = 90 ms, auch nach Schwung. Waagerecht hart begrenzt. Mausrad/Touchpad bleiben hart begrenzt (Gummiband nur nach Fingergesten).
- Zwei-Finger-Tipp = Rückgängig, Drei-Finger-Tipp = Wiederholen: höchstens 250 ms vom ersten Aufsetzen bis zum letzten Abheben, kein Finger > 10 px bewegt. Einstellung „Finger“, Standard an.
- Finger werden ignoriert, solange der Stift schreibt, radiert oder in Reichweite ist (Handballen), und wenn sie auf einer Leiste/einem Menü aufsetzen. Das Lineal lässt sich weiter mit dem Finger greifen.

## Auswahl mit dem Finger (16.12., Lucas Vorgabe)

- Ob eine Geste die Auswahl oder die Ansicht bewegt, entscheidet der **erste** Finger beim Aufsetzen (Auswahlrahmen + 8 pt Rand für die Fingerkuppe). So springt eine Geste nie mitten drin zwischen Scrollen und Verschieben.
- Auf der Auswahl: ein Finger verschiebt, zwei Finger skalieren und drehen um ihren Mittelpunkt (gleichzeitig verschieben). Die Schritte werden zu einer Gesamtabbildung verkettet und live über `apply_drag` auf die Originale angewendet; Abheben des letzten Fingers schreibt **einen** Undo-Schritt (wie beim Stift-Ziehen). Kein Schwung beim Verschieben der Auswahl, kein Einrasten beim Drehen (frei wie bei iPad-Apps).
- Antippen außerhalb hebt die Auswahl auf; Antippen auf ihr ändert nichts.

## Kontextmenü bei langem Fingerdruck (16.12., Lucas Vorgabe)

- Langer Druck = ein Finger 500 ms ruhig (< 10 pt Bewegung). Bewegt er sich vorher, wird gescrollt und es gibt kein Menü (Test „langer Druck vs. Scrollen“). Zwei Finger lösen nie ein Menü aus.
- Rückmeldung: ab 120 ms wächst an der Druckstelle ein Ring in Akzentfarbe, der sich bis 500 ms schließt; das Menü blendet in 200 ms ein (leicht von unten). Mit ausgeschalteten Animationen: fester Ring, Menü sofort. **Vibration gibt es am Surface nicht** (kein Vibrationsmotor, Windows bietet für Touch keine haptische Rückmeldung) – daher nur optisch.
- Auf der Auswahl: Kopieren, Ausschneiden, Duplizieren, Löschen, Farbe (Favoriten), Strich dünner/dicker (×1/1,4 bzw. ×1,4, nur Striche), In den Vordergrund/Hintergrund, Als Sticker speichern. Auf einem einzelnen Strich/Objekt ohne Auswahl wird dieses ausgewählt und dasselbe Menü gezeigt (oberstes Element, 8 pt Toleranz). Auf leerer Fläche: Einfügen, Bild einfügen, Textfeld an der Druckstelle, Bildschirmausschnitt.
- z-Reihenfolge gab es noch nicht: `selection::reorder_items` verschiebt die Auswahl je Ebene ans Ende (vorne) bzw. an den Anfang (hinten), Reihenfolge innerhalb der Auswahl bleibt, IDs bleiben (Netz-Cache), ein Undo-Schritt (Ebene ersetzen). Strichstärke über `selection::scale_stroke_widths`.
- Menü in der Popover-Optik der Werkzeugleiste (`theme::float_frame`, Radien/Schatten aus `theme.rs`), Zeilen 44 px, neben dem Finger zur Bildmitte hin (nicht darunter). Schließt bei Auswahl eines Punkts, Tipp/Klick daneben (ohne dabei die Auswahl aufzuheben), Esc oder Stiftstrich. Solange es offen ist, bedient der Stift es wie eine Maus (Capture aus).

## Sticker: ganze Auswahl übernehmen (16.12., Lucas Fehlerbericht)

- Ursache „nur die Hälfte“: Das Lasso zählte bei Strichen die **Punkte** im Lasso (mindestens 60 %). Vorlagen-Elemente (Koordinatensystem, Tabelle, Zahlenstrahl …) bestehen aus Linien mit nur zwei Punkten; lag ein Endpunkt knapp außerhalb (Lasso von Hand, Ecken abgeschnitten), waren das 50 % und die ganze Gitterlinie/Achse fehlte – in Auswahl, Sticker, Kopieren, Ausschneiden und Duplizieren gleichermaßen (alle nehmen die Lasso-Auswahl). Jetzt zählt der Anteil der **Strichlänge** im Lasso (Abschnitte ≤ 4 pt abgetastet, höchstens 64 Stichproben je Abschnitt; Handschrift kostet so viel wie vorher). Schwelle bleibt 60 %.
- Speichern/Kopieren selbst haben nichts verloren: `collect_items` nimmt alle Typen (Striche, Formen = Striche, Text, Haftnotizen, Klebeband, Bilder samt Bilddaten), der Sticker-Rahmen ist das umgebende Rechteck inklusive Strichbreite und Haftnotiz-Rand plus 4 pt.
- **Gruppen gibt es im Datenmodell nicht** (`Item` = Strich, Bild, Text). Vorlagen werden beim Einfügen bewusst in einzelne Striche/Textfelder zerlegt (Radierer, Undo, Export ohne Sonderfälle). Ein Lasso um mehrere Vorlagen erfasst jetzt jede vollständig (Test). Ein eigenes Gruppen-Konzept wurde nicht eingeführt.
- Eine „Auswahl exportieren“-Funktion gibt es nicht; Export arbeitet seitenweise und war nicht betroffen.
- Vor dem Speichern zeigt ein kleiner Dialog (Modal wie „Element einfügen“) die Vorschau mit Elementzahl; „Speichern“ (Enter) / „Abbrechen“ (Esc). Solange er offen ist, bedient der Stift ihn wie eine Maus.
- Die Sticker-Vorschau (Dialog und Ablage) zeichnet jetzt alles: Textmarker mit Deckkraft, alle Textzeilen in echter Größe, Haftnotiz-/Klebeband-Fläche und Bilder als echte Bilder (Texturen über den vorhandenen Bild-Cache, Dekodieren im Hintergrund) statt grauer Platzhalter.

## Seitentaste: nach dem Lasso zurück zum Stift (16.12., Lucas Vorgabe)

- Die Seitentaste gilt pro Aufsetzen: mit gedrückter Taste aufgesetzt = Lasso für diesen Kontakt, sonst das gewählte Werkzeug. Wird die Taste **mitten im Lasso-Strich** losgelassen, wird das Lasso noch fertig ausgewertet (sonst wäre die Auswahl verloren); jedes folgende Aufsetzen ohne Taste ist sofort wieder Stift. Zusätzlich setzt jedes Schweben (kein Kontakt) den Seitentasten-Zustand zurück, falls ein Absetzen verloren ging.
- Die Auswahl bleibt nach dem Loslassen bestehen. Entscheidung beim Aufsetzen als reine Funktion `barrel::floating_down` (Werkzeug, Treffer, darf ziehen): auf der Auswahl → verschieben/skalieren/drehen; daneben → Auswahl aufheben **und im selben Aufsetzen** normal schreiben/radieren (erster Strich wird nicht verschluckt); Radierer-Rückseite zieht nie. Ist das Lasso selbst gewählt, entscheidet weiter das Lasso.
- Maus geht über dieselbe Funktion (gleiches Verhalten). Finger schreiben nie: Antippen daneben hebt die Auswahl nur auf, ein Finger auf ihr verschiebt sie (unverändert).

## Menüs schließen bei Tippen außerhalb (16.12., Lucas Vorgabe)

- Der Stift wird im Capture-Rechteck nativ verbraucht, egui sieht ihn dort nicht. Deshalb bleibt der Capture auch bei offenem Menü (Popover, Farbwähler, Fingermenü) an; die Flächen aller sichtbaren schwebenden egui-Ebenen über der Schreibfläche werden als **Aussparungen** übergeben (`PenInput::set_capture_holes`, +2 pt Rand). Im Menü bedient der Stift die Oberfläche wie eine Maus, daneben kommt das Aufsetzen nativ an.
- Natives Aufsetzen bei offenem Menü: `Popup::close_all` + Fingermenü zu, dann je nach Einstellung „Neben einem offenen Menü gleich schreiben“ (Standard an) normal weiter (Strich ohne Verlust des ersten Punkts) oder Strich verwerfen. Reine Entscheidung in `app/menus.rs`.
- Dialogfenster (Vorlagen, Einstellungen, Befehlspalette) schalten den Capture weiterhin ganz ab.
- Änderungen in Menüs wirken sofort (Farbe, Dicke …) und bleiben beim Schließen erhalten. Finger/Maus daneben und Esc schließen wie bisher über egui.

## Mehr Optionen beim langen Drücken (16.12., Lucas Vorgabe)

- Aufbau: oben eine **Symbolzeile** (höchstens 5 Symbole à 44 px, Tooltip mit Namen), darunter Zeilen; sind es mehr als 6, stehen 5 da und der Rest unter „Mehr …“ (mit „Zurück“). Auswahlmöglichkeiten (Form, Farbe, Dicke, Deckkraft, Markieren, Vorlage, Papierfarbe, anderes Dokument, Lesezeichen, Link) öffnen ein Untermenü im selben Rahmen. Anordnung als reine Logik in `touch_actions.rs`.
- Kontexte: Auswahl/Objekt; leere Fläche; die Seitenaktionen hängen im Flächenmenü unter „Seite N …“ (Langdruck auf leerer Fläche trifft immer auch eine Seite – ein eigener Langdruck-Kontext „Seite“ wäre nicht unterscheidbar). „Bildschirmausschnitt“ bleibt im Flächenmenü.
- Position: neben dem Finger zur Bildmitte hin, dann auf den Bildschirm (`content_rect`, 8 pt Rand) geklemmt (`menu_origin`, Größe aus dem letzten Frame); höher als der Bildschirm → scrollt.
- Einstellungen → „Langdruck-Menü“: je Aktion „Anzeigen“ und „Symbolzeile“ (höchstens 5 je Menü), „Zurücksetzen“. Gespeichert als Namenslisten; unbekannte Namen (neuere Version) werden übersprungen, statt die Einstellungen zu verwerfen.
- „Hier einfügen“ (Haftnotiz, Form, Tabelle, Formel, Koordinatensystem, Bild): Einfügeort `insert_at` (Seite + Punkt der Druckstelle) wird vom nächsten Einfügen verbraucht; Abbrechen des Vorlagendialogs verwirft ihn. Formel = Dialog „Rechnung“, Koordinatensystem/Tabelle = Vorlagendialog auf dem passenden Reiter. Form: Rechteck, Kreis, Dreieck, Linie, Pfeil (≈ 3 cm) als Strich mit dem aktuellen Stift, danach ausgewählt.
- Seite: davor/danach/duplizieren/löschen/Markieren/Lesezeichen über die vorhandenen Seitenaktionen (Lesezeichen = Seitentitel fürs Inhaltsverzeichnis), drehen = Hoch-/Querformat tauschen (Inhalt bleibt stehen, wie „Ausrichtung“ im Seitenmenü), Vorlage/Papierfarbe nur für diese Seite, Export als PDF (nur diese Seite) bzw. PNG 150 dpi. „In anderes Dokument“: Liste der anderen offenen, beschreibbaren Notizen; Kopieren hängt die Seite dort ans Ende (wie M15.2, mit Assets), Verschieben löscht sie zusätzlich hier (eigener Undo-Schritt je Notiz); die letzte Seite kann nur kopiert werden.
- Gruppen/Links: neues optionales Feld `extra` an Strich, Bild und Text (`ItemExtra`, geboxt – Elemente ohne Angaben bleiben so groß wie bisher; `skip_serializing_if` leer). Alte Dateien laden unverändert (Feld fehlt = leer), ältere Programme ignorieren das Feld; Dateiformat bleibt v4. Gruppen hängen nicht an IDs (die sich beim Verschieben ändern), sondern an einer Gruppen-ID im Element: Lasso und Antippen wählen immer die ganze Gruppe, Kopien/Duplikate bekommen eine neue Gruppen-ID. Gruppieren/Aufheben ist ein Undo-Schritt (`ReplaceItem`).
- Deckkraft: 100/75/50/25 % für Striche und Text (Alpha der Farbe; Bilder haben kein Deckkraft-Feld und bleiben).
- Link: Adresse (`https://`, `mailto:`, „example.org“) oder Seite („Seite 3“, „S. 3“, „#3“, „3“). Geöffnet wird mit **Finger-Tipp** auf das Element oder „Link öffnen“ im Langdruck-Menü (Stift schreibt weiter normal). Verlinkte Elemente zeigen oben rechts ein kleines Link-Zeichen.

## Ruckler- und Fehlersuche (16.12., A6)
- Seiten sind Copy-on-write (`SharedPage` = `Arc<Page>` mit `Deref`/`DerefMut` über `Arc::make_mut`). Kopien des Dokuments fürs Autosave/Export teilen unveränderte Seiten; vorher kostete der Schnappschuss bei 100 vollen Seiten ~33 ms im UI-Thread (spürbarer Hänger alle paar Sekunden). Schreibender Zugriff kopiert nur die betroffene Seite, und nur solange ein Speichervorgang sie noch hält. Dateiformat und Journal unverändert (serialisiert wie `Page`).
- Durchstreichen-Geste: Überdeckung nach Strichlänge (wie das Lasso seit A2), Schwelle unverändert 50 %.

## Bedienung (B5, 16.12.)

- **Lesezeichen:** Ein Lesezeichen ist weiterhin der Seitentitel (Inhaltsverzeichnis wie bisher daraus); neu ist eine Farbe je Lesezeichen (`Page::bookmark_color`, optional, `skip_serializing_if` leer – alte Dateien laden, ältere Programme ignorieren das Feld, Format bleibt v4). Sechs feste Farben im Seitenmenü (Standard Blau wird nicht eigens gespeichert), farbiges Band an der Miniatur, farbiger Punkt im „Inhalt“-Menü. Titel löschen entfernt die Farbe im selben Undo-Schritt.
- **Anheften in der Bibliothek:** Notizen und Ordner über das Kachelmenü „Anheften“/„Lösen“. Angeheftete stehen im jeweiligen Ordner ganz oben (stabile Sortierung, die gewählte Sortierung gilt innerhalb beider Gruppen) und tragen eine gezeichnete Stecknadel. Gespeichert in den Einstellungen (`pinned`: Pfad → Zeitpunkt), wandert beim Umbenennen/Verschieben mit und wird wie Ordnerfarben nicht exportiert (gerätespezifisch).
- **Farbpaletten (GPL):** Einstellungen → Stift → „Farbpalette“: Export der Favoritenfarben als GIMP-Palette (`.gpl`, versteht auch Inkscape/Krita/Aseprite), Import fügt Farben zu den Favoriten hinzu (vorhandene bleiben, Doppelte übersprungen, höchstens 256). Das Format kennt keine Deckkraft: importierte Farben sind deckend, exportiert wird nur der Farbton. Fehlerhafte Dateien → Statusmeldung mit Zeilennummer.
- **Stift- und Maustasten belegen:** Seitentaste und Maustasten Mitte/Rechts/Zurück (X1)/Vor (X2) sind mit Aus, Lasso, Radierer, Textmarker, einer Farbe oder einer Aktion aus der Kürzelliste belegbar (Einstellungen → Stift, Tabelle statt der bisherigen Auswahl „Seitentaste“). Seitentaste wie bisher nur für den mit gedrückter Taste aufgesetzten Strich; „Farbe“ = aktiver Stift in diesem Farbton (Deckkraft bleibt), „Aktion“ läuft beim Aufsetzen einmal und der Strich schreibt nicht. Maustasten wirken beim Drücken über der Schreibfläche und wechseln dauerhaft (wie ein Klick in der Leiste); die linke Taste ist nie belegbar, die Radierer-Rückseite bleibt fest der Radierer. Standard: Seitentaste Lasso, Maustasten aus (= Verhalten wie bisher). Migration: neues Feld `buttons` mit Stand `buttons_rev`; fehlt der Stand (ältere Datei), wird `barrel_button` einmalig übernommen. `barrel_button` bleibt in der Datei, damit ältere Programmversionen weiterlaufen.
- **Werkzeugleisten-Profile:** Je ein Profil für Quer- und Hochformat (schwebend ja/nein, ausgeblendete Elemente: Seitenleiste, Rückgängig/Wiederholen, einzelne Stifte, Text, Lineal, Laser, Sticker, Ausschnitt, Präsentieren, Zoomanzeige; Lasso, Farben und Menüs bleiben immer). Die Ausrichtung folgt dem Seitenverhältnis des Fensters (höher als breit = Hochformat; minimiert = keine Änderung) – das deckt das Drehen des Surface ab, ohne Sensor-API. Automatischer Wechsel abschaltbar (dann gilt immer das Querformat-Profil). Das bisherige Häkchen „schwebend“ schreibt in das gerade geltende Profil. Standard: beide Profile zeigen alles und schweben – Aussehen unverändert; ältere Einstellungen übernehmen ihre Wahl „schwebend“ in beide Profile (`toolbar_profiles_rev`). Ein ausgeblendetes Werkzeug erscheint trotzdem, solange es aktiv ist.

## Zeichenhilfen und Messen (16.12., B2)
- Einrasten beim Drehen (`app/snap.rs`): magnetisch auf Vielfache von 15° mit ±3° Fangbereich, dazwischen frei. Gilt für Lasso-Drehen mit dem Stift-Anfasser, Zwei-Finger-Drehen der Auswahl (rohe Drehschritte werden summiert und der eingerastete Gesamtwinkel angewendet, sonst würde jeder kleine Schritt einzeln auf 0 gerastet) und das Lineal. Ersetzt die bisherigen Sonderfälle (Lasso 90°/±4°, Lineal 15°/±2°).
- Zeichenhilfen (`app/aids.rs`, Zustand/Eingabe in `app/ruler.rs`): Der Lineal-Knopf blendet wie bisher ein; ist eine Hilfe sichtbar, öffnet er ein Popover mit Auswahl Lineal/Geodreieck/Winkelmesser/Zirkel, Radius (Zirkel) und „Ausblenden“. Die zuletzt gewählte Art bleibt für das nächste Einblenden (nur während der Sitzung, keine neue Einstellung). Striche rasten über eine gemeinsame Führung (`Guide`: Gerade oder Kreis) ein.
  - Geodreieck: 16 cm lange Kante mit cm-Skala (0 in der Mitte), Gradskala 0–180°, alle drei Kanten führen. Dreh-Knopf nahe der Spitze, rastet in 15°-Schritten.
  - Winkelmesser: Halbkreis (r = 6 cm) mit Gradskala, Grundlinie + verstellbarer Messarm; angezeigt wird der Winkel zwischen beiden (0–360°, eine Nachkommastelle). Zum Messen zweier Linien: Grundlinie per Drehen auf die erste, Arm auf die zweite legen. Grundlinie und Arm führen auch Striche (Linie im eingestellten Winkel zeichnen).
  - Zirkel: Mittelpunkt ziehen verschiebt, Griff ziehen setzt Radius (auf ganze mm) und Richtung; Radius auch als Zahl im Popover. Striche, die am Kreis beginnen, werden auf den Kreis gelegt (Bogen = so weit man zieht, Kreis = einmal herum); Zwischenpunkte werden entlang des Bogens aufgefüllt und nach der Glättung wieder auf den Kreis gelegt.
- Messwerkzeug (`app/measure.rs`, Rechnen in `ink-core/src/measure.rs`): Zugang über den Lineal-Knopf („Messen“) und das Langdruck-Menü der leeren Fläche („Messen (Länge, Fläche, Winkel)“). Eine schwebende Leiste unten (Theme-`float_frame`) wählt Länge/Fläche/Winkel, zeigt den Wert und bietet „Kalibrieren …“, „Beschriften“, „Neu“, „Fertig“. Punkte setzen Stift und Maus (Finger verschieben weiter die Ansicht); vorhandene Punkte lassen sich ziehen. Die Leiste wird aus dem Stift-Capture ausgespart.
  - Maßstab je Seite als neues optionales Feld `Page.scale` (`MeasureScale`: Einheiten je Punkt, Einheit, optional Maßstabszahl), `skip_serializing_if` leer, alte Dateien laden unverändert (Test mit Fixture v3). Änderung ist ein Undo-Schritt (`Change::SetPageScale`). Ohne Maßstab: cm auf dem Papier.
  - Kalibrieren: „Maßstab 1 : n“ (mm/cm/m/km) oder „Bekannte Strecke“: die gerade gemessene Länge entspricht x <beliebige Einheit> (deckt „1 cm = x Pixel“ und Maßstabsleisten von Plänen ab).
  - Beschriften: Messlinie (aktueller Stift) und Wert (Textgröße/-farbe der Text-Einstellungen) als gruppierte Elemente, ein Undo-Schritt. Zahlen mit drei gültigen Stellen und Komma.
- Legenden (`app/callout.rs`): Langdruck auf leere Fläche → „Legende hier einfügen“ (Stelle = Druckpunkt) oder ⋯-Menü → „Legende einfügen“ (Mitte der Ansicht). Eingefügt werden ein Textfeld mit hellem Hintergrund (wie Haftnotiz, wächst mit dem Text) rechts oberhalb der Stelle (am Seitenrand links bzw. darunter) und eine Zeigerlinie mit Pfeilspitze im aktuellen Stift – als Gruppe, also gemeinsam verschiebbar; ein Undo-Schritt. Der Text wird sofort bearbeitet (Platzhalter „Legende“ wird durch die Eingabe ersetzt, leere Eingabe entfernt das Textfeld). Die Linie folgt dem Feld nicht einzeln (kein Verbinder-Modell, bewusst einfach gehalten). Im ⋯-Menü steht außerdem „Messen …“.

## PDF-Text und Anmerkungen (16.12., B3)

- Werkzeug **„PDF-Text“** (Knopf neben dem Laser, nur sichtbar, wenn das Dokument PDF-Seiten hat): Stift/Maus zieht eine Auswahl von Zeichen zu Zeichen. Die Zeichen mit Boxen holt der PDF-Dienst einmal je Seite im Hintergrund (`Engine::page_chars`, zwischengespeichert in `PdfView`); die Auswahl-Logik ist rein (`ink_pdf::text`, testbar ohne pdfium). Über der Auswahl eine Leiste in Popover-Optik: Kopieren, Markieren, Unterstreichen, Durchstreichen, Wellig, 5 Farben. Esc hebt die Auswahl auf. Das Werkzeug wird in den Einstellungen als Stift gespeichert (ältere Versionen lesen sie weiter).
- Markierungen sind **gewöhnliche Striche** (Textmarker halbtransparent über der Zeile bzw. Kugelschreiber-Linie, Welle als Zickzack), je Zeile einer, alle einer Markierung in einer Gruppe (Lasso wählt die ganze Markierung). Art und Text stehen als optionales `markup` in `ItemExtra` (serde default, `skip_serializing_if`): alte Dateien laden unverändert, ältere Programme zeigen einfach Striche; Radieren, Export und Undo funktionieren ohne Sonderfall. Unbekannte Arten gelten als Markierung.
- **Annotationsliste:** Umschalter „Anmerkungen“ in der Seitenleiste (neben „Auswählen“) zeigt statt der Miniaturen alle Lesezeichen (Seitentitel), Seitenmarkierungen, markierten PDF-Texte (eine Markierung über mehrere Zeilen = ein Eintrag) und Haftnotizen, je Seite von oben nach unten; Antippen springt zur Seite. Gesammelt wird bei offener Liste höchstens alle 0,5 s (`annot::collect`), nie pro Strich-Ereignis.
- **Export der Anmerkungen** („Exportieren“ über der Annotationsliste): TXT (je Seite eingerückt, `[Art] Text`), CSV (Semikolon, Felder in Anführungszeichen, UTF-8 mit BOM und CRLF – öffnet so direkt im deutschen Excel), Markdown (Überschrift je Seite; Markiert `==…==`, Durchgestrichen `~~…~~`, Unterstrichen/Wellig `<u>…</u>`, Notiz als Zitat; PDF-Text wird maskiert). Zeilenumbrüche im Text werden zu Leerzeichen.
- **Gesten am PDF** (Schalter in der Leiste von „PDF-Text“ und in den Einstellungen unter „PDF“, Standard aus): Beim Absetzen eines Stift-Strichs (nicht Textmarker, nicht eingerastete Formen) auf einer PDF-Seite prüft die reine Formerkennung `app/pdf_gesture.rs::classify`: geschlossene Schleife mit erreichten Ecken und Punkten am Rand = Rechteck, sonst Einkreisen; offene, flache, gerade Linie = Unterstreichen; zwei gerade, achsenparallele Schenkel (je ≥ 25 pt), einer waagerecht, einer senkrecht = L. Mindestmaße (20 pt, Weg höchstens 1,15 × Sehne) halten normale Schrift (auch flaches „mmm“) heraus. Unterstreichen/Einkreisen werden nur zur Geste, wenn dabei PDF-Text getroffen wird (sonst bleibt der Strich) und markieren ihn mit der gewählten Farbe. Rechteck/L rendern den Bereich wie im Export (PDF + Notizen, 3 px/pt, höchstens 3000 px) im PDF-Dienst und legen ihn als Bild in die Windows-Zwischenablage; Strg+V fügt ihn hier oder in einem anderen Dokument in Originalgröße ein (die App merkt sich Pixelmaß und Punkt je Pixel des zuletzt kopierten Bereichs), andere Programme bekommen das Bild normal.

## Stifte und Linien (B1, 16.12.)
- Strichart (`dash`) und Linienenden (`ends`) stehen als optionale Felder in `StrokeStyle` (serde default, nur geschrieben wenn ≠ durchgezogen/keine). Damit gelten sie automatisch je Stifttyp (`Settings::pens`), bleiben bei Farbwechseln erhalten und landen im Strich. Alte Dateien laden unverändert; Format bleibt v4.
- Gespeichert wird weiter die echte Punktfolge. Die Zerlegung in Teilstriche und Endformen (`ink_core::line_style::layout`) wird beim Tessellieren, im PDF-/PNG-Export (`styled_compact_shapes`) und in der Sticker-Vorschau gleich berechnet. Durchgezogene Striche ohne Enden nehmen den bisherigen Weg (`is_plain`), Schreiben bleibt also genauso schnell.
- Muster skalieren mit der Strichbreite (Strich 4·b+3, Lücke 2,5·b+2 pt). Pfeil nur am Ende, Doppelpfeil/Punkt/Querstrich an beiden Enden; die Linie endet unter der Pfeilspitze.
- Gerade-Linie-Stift: Schalter „Gerade Linie“ je Stifttyp (`PenExtra::straight`, Einstellungen). Schon beim Schreiben wird nur Anfang → Stiftspitze gezeigt; beide Enden bekommen den bisher stärksten Druck (beim Abheben wird die Linie nicht dünner). Glättung, Formerkennung und Durchstreichen-Geste sind für diese Striche aus.
- Formen füllen: Einstellung „Füllung“ (keine/Fläche/Schraffur/Kreuzschraffur) + Deckkraft je Stifttyp (`PenExtra`). Angewendet wird sie auf **erkannte geschlossene Formen** (Ellipse, Vieleck); freie Striche bleiben ungefüllt. Gespeichert als optionales `StrokeStyle::fill` (Farbe = Stiftfarbe mit Füll-Deckkraft). Geometrie in `ink_core::fill` (Ohrenschneiden, Gerade-Ungerade-Schraffur bei 45°, ≤ 200 Ecken), gleich für Seite, PDF/PNG (eigenes Pfadobjekt unter dem Umriss) und Sticker-Vorschau. Umfärben einer Auswahl färbt die Füllung mit. Zuletzt benutzte Stile merken sich keine Füllung.
- Handschrift-Hilfslinie (Standard an, Schalter im Stift-Popover): aus den letzten ≤ 16 Strichen derselben Seite (≤ 20 s alt) wird die Zeile des laufenden Strichs bestimmt (Mitte ±0,9 Schrifthöhen, sehr hohe Striche zählen nicht) und deren Grundlinie als 40-%-Quantil der Unterkanten geschätzt (Unterlängen stören so nicht). Ab zwei Strichen in der Zeile erscheint eine dezente Akzentlinie bis ein Stück voraus; nach dem Absetzen bleibt sie 1,8 s und blendet dann aus. Nur Anzeige (egui-Overlay), nichts wird gespeichert; Textmarker, Formen und Gerade-Linie-Striche zählen nicht.
- Handschrift aufräumen: Knopf in der Auswahlleiste (eigenes gezeichnetes Symbol, nur wenn mindestens zwei Schriftstriche ausgewählt sind). `ink_core::tidy`: Zeilen gruppieren, je Zeile Grundlinie per Ausgleichsgerade (zweiter Durchgang ohne Unterlängen), Zeile waagerecht drehen (höchstens ±0,4 Steigung, Drehpunkt links), Buchstaben nahe der Grundlinie zu 80 % einrasten, Zeilengröße behutsam an die typische angleichen (0,85–1,18). i-Punkte/Akzente werden mit ihrer Zeile gedreht, aber nicht eingerastet. Formen (gefüllt) und Textmarker bleiben unberührt. Ein Undo-Schritt (`ReplaceItem`), Rückgängig stellt das Original her.
- Kurven (Splines): Schalter „Kurve“ je Stifttyp. Beim Absetzen wird der Strich zu einer zentripetalen Catmull-Rom-Kurve durch ≤ 24 Stützpunkte (Ramer-Douglas-Peucker, ≈ 2 Bildschirmpunkte Abweichung; fast geschlossene Striche werden geschlossen). Neues optionales Feld `Stroke::curve` (Stützpunkte, auch in `StrokeV4`; alte Dateien = keins); `points` bleibt die abgetastete Kurve, daher funktionieren Darstellung, Export, Radieren ohne Sonderfall. Ist genau eine Kurve mit dem Lasso ausgewählt, erscheinen die Stützpunkte als Anfasser; Ziehen formt live um, ein Undo-Schritt je Ziehen (`DragKind::CurvePoint` über die vorhandene Lasso-Logik). Verschieben/Skalieren/Drehen bildet die Stützpunkte mit ab; Radierer-Teilstücke werden gewöhnliche Striche. Aufräumen lässt Kurven unberührt.

## Vorlagen und Elemente (B4, 17.12.)
- Neue Papierarten Hexagonal (Kantenlänge = Abstand, Spitze oben), Isometrisch (senkrecht + ±30°), Logarithmisch (einfach-logarithmisch: senkrecht Dekaden à 10 × Abstand von unten, waagerecht linear mit jeder 10. Linie kräftig) und Smith-Diagramm (Impedanz, mittig, 15 mm Rand, feste Werte 0,2/0,5/1/2/5) als weitere `PaperKind`-Varianten am Ende der Liste. Alles entsteht in `PaperTemplate::marks`, damit Seite, Miniaturen und PDF-/PNG-Export ohne Sonderfall mitziehen; Kanten werden auf den sichtbaren Ausschnitt beschnitten (Liang-Barsky). Alte Dateien kennen die neuen Namen nicht und laden unverändert.
- Eigene Papiervorlagen (`app/paper_presets.rs`): Im Seiten-Menü unter den Papierarten „Abstand und Ränder …“ (Abstand frei 0,5–50 mm, Schalter „Ränder freilassen“ mit vier Rändern bis 100 mm; Ziehen zeigt live, ein Undo-Schritt), darunter „Eigene“ mit gespeicherten Vorlagen (Antippen wendet an, „Bearbeiten“ zeigt ✕ zum Löschen) und Namensfeld + „Speichern“ (Art, Abstand, Farben, Ränder; gleicher Name ersetzt). Liste als `papiervorlagen.json` in `<Speicherordner>\.schreibapp` (wie Sticker), höchstens 50, unlesbare Datei = leere Liste. Ränder als neues optionales Feld `PaperTemplate::margins_mm` (nur geschrieben, wenn gesetzt): das Muster wird in `marks` auf den Innenbereich beschnitten, daher ziehen Miniaturen und Export mit; alte Dateien laden unverändert.
- SVG-Export (`ink_core::svg`, pdfium-Teil in `ink-pdf/src/svg_export.rs`): Im Menü „Exportieren“ „Seite als SVG“ und – bei Lasso-Auswahl – „Auswahl als SVG“. Gleiche Geometrie wie der PDF-Export (Strich-Umrisse als gefüllte Pfade mit Nonzero-Regel, Füllungen/Schraffuren, Papiermuster gruppiert nach Farbe/Stärke, Textmarker mit `mix-blend-mode:multiply`, Bleistift leicht transparent). Bilder werden als Base64 eingebettet, der Zuschnitt über eine verschachtelte `viewBox` (kein Neukodieren). Text als echte `<text>`-Zeilen (Ubuntu Light, sonst Segoe UI/sans-serif). PDF-Seiten lassen sich nicht als Vektor übernehmen: der PDF-Hintergrund wird mit ≈ 216 dpi (höchstens 4000 px) gerastert und als PNG eingebettet, Notizen bleiben Vektoren. Auswahl: transparenter Grund, zugeschnitten auf die Elemente + 6 pt Rand. Der Export läuft wie PDF/PNG im PDF-Dienst (ein zusätzlicher `ExportKind::Svg`).
