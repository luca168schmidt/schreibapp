# Fortschritt

## Eine Datei, ein Stand (24.12.)

Was in der App steht, steht auch im Ordner, und umgekehrt. Unter Linux in der laufenden App geprüft (Maus), **auf dem
Surface noch nicht**. Gründe in `DECISIONS.md`, letzter Abschnitt.

| Änderung | Testen |
|---|---|
| Keine `Name.original.pdf` mehr neben der PDF | Neue PDF öffnen, schreiben, Strg+S: im Ordner liegt nur die eine Datei |
| Beim Wechsel in ein anderes Programm wird sofort gespeichert | In eine PDF schreiben, gleich in den Explorer wechseln, PDF in Edge öffnen: Der Strich ist da |
| Strg+S nennt den Speicherort | Strg+S drücken, Meldung unten lesen |
| Notizen standen in Edge auf der falschen Seite (PDFs mit gemeinsamen Seiten-Ressourcen) | PDF mit mehreren Seiten auf jeder Seite anders beschriften, speichern, in Edge ansehen |
| In Edge oder Acrobat geänderte PDFs: Änderung sichtbar, Striche bleiben bearbeitbar | Tab schließen, PDF in Edge markieren und speichern, wieder in der App öffnen, einen alten Strich radieren |
| Offene Datei wird von außen geändert: neuer Stand erscheint nach wenigen Sekunden | Unter Windows sperrt die App offene Dateien, deshalb nur bei „Schreibgeschützt öffnen“ sichtbar |
| Speichern über eine Verknüpfung (Symlink) ändert die Datei dahinter | – |

## Bedienung 24.12. (abends): langes Drücken, Wischen, Zurückholen

**Kurz:** Lucas Wunsch, eigene Farben durch langes Drücken zu löschen, und dieselbe Frage für die ganze App: Wo erwartet
man eine direkte Bedienung und bekommt keine? „Lange drücken“ heißt überall 0,5 s halten, ein Ring schließt sich dabei.
Es geht mit Finger, Stift und Maus. Dateiformat unverändert. Tests: 495 (18 neu). Geprüft unter Linux mit Maus und
nachgestelltem Finger, **auf dem Surface mit Stift und Finger noch nicht.**

### Neu

| Funktion | Testen |
|---|---|
| Eigene Stiftfarbe löschen, Standardfarben bleiben | Farbe in der Leiste oder im „+“-Menü lange drücken. Mit Dunkelblau, Blau, Rot, Grün oder Schwarz: Hinweis, nichts passiert. Fehlt eine Standardfarbe von früher: „+“ → „Bearbeiten“ → „Standardfarben zurückholen“ |
| „Zurückholen“ oder „Rückgängig“ direkt in der Meldung | Nach dem Löschen einer Farbe, eines Stickers, einer Seite oder Auswahl, nach dem Verschieben einer Notiz unten auf den Knopf tippen (6 s lang) |
| Sticker, Preset, eigene Seitenvorlage, „Zuletzt benutzt“ löschen | Eintrag im jeweiligen Menü lange drücken |
| Einstellungen eines Werkzeugs öffnen | Stift, Radierer, Lasso, Text oder Lineal lange drücken, auch wenn es nicht gewählt ist |
| Rückgängig und Wiederholen laufen weiter | Knopf gedrückt halten |
| Zoomstufen | Zoomanzeige lange drücken oder rechts klicken |
| Notizen auf Ordner ziehen | Bibliothek: Kachel mit der Maus auf einen Ordner oder den Pfad oben ziehen. Mit Finger und Stift erst kurz halten |
| Seite auch hinter eine andere legen | Seitenleiste: Seite auf die untere Hälfte einer anderen ziehen |
| Text bearbeiten ohne Text-Werkzeug | Mit dem Finger doppelt auf ein Textfeld tippen |
| Tab-Menü mit „Schließen“ und „Andere schließen“ | Tab lange drücken |
| Zuletzt geöffnete Datei aus der Liste nehmen | Bibliothek: Eintrag lange drücken |

### Behoben (mit Ursache)

| Fehler | Ursache | Testen |
|---|---|---|
| Wischen in der Seitenleiste verschob Seiten im Dokument | Jede Berührung mit Bewegung galt als Ziehen | Mit dem Finger über die Seiten wischen: Sie rollen. Halten und dann ziehen sortiert um |
| Wischen über die Tabs sortierte sie um | Dieselbe Ursache | Über die Tabs wischen |
| Zoomanzeige antippen sprang auf Seite 1 | Einpassen setzte auch die Position zurück | Auf Seite 5 die Zoomanzeige antippen |
| Langes Drücken löschte auch Standardfarben, ohne Meldung | Die Farbleiste hatte keinen Schutz | – |
| Sticker ließ sich nicht löschen („No such file“) | Der Papierkorb-Ordner entsteht erst mit der ersten gelöschten Notiz | nur bei leerem Papierkorb |
| Am Rand eines Tabs passierte beim Antippen nichts | Nur die Schrift reagierte | Tab links neben dem Namen antippen |
| Beim schnellen Ziehen wurde der falsche Tab aktiv, schmale und breite Tabs sprangen hin und her | Aktiviert wurde erst nach dem Umsortieren | Tab mit der Maus zügig wegziehen |
| Bibliothek-Symbol tat beim zweiten Antippen nichts | Es öffnete nur | Symbol zweimal antippen: zurück in der Notiz |

## Rückmeldung vom Surface 24.12.: Radierer und Stiftfarben

| Wunsch | Ursache oder Umsetzung | Testen |
|---|---|---|
| Radierer wird beim schnellen Hin und Her größer | Gab es noch nicht. Neues Modul `ink_core::rub`: Ab zwei Richtungswechseln in 0,6 s wächst der Kreis mit der Geschwindigkeit, höchstens auf das Sechsfache; langsamer werden oder absetzen macht ihn wieder klein | Mit Radierer oder Stift-Rückseite schnell über eine beschriebene Stelle reiben. Danach langsam eine Linie radieren: Größe bleibt. Abschalten: Radierer antippen → „Wächst bei schnellem Reiben“ |
| Beliebig viele eigene Stiftfarben | Fehler: Das „+“-Menü schloss sich nach der ersten eigenen Farbe (die Kennung des Knopfs hing von der Zahl der Farbpunkte ab), und die nächste Farbe ersetzte die vorige | „+“ → Farbe wählen → daneben tippen: Der Punkt bleibt. Mehrere hintereinander: „Behalten und weitere wählen“. Entfernen: „+“ → „Bearbeiten“ → Farbe antippen |

Mit 40 Farben geprüft: Passen nicht alle Punkte in die Leiste, stehen dort die ersten und die aktuelle Farbe, im „+“-Menü
alle. Werkzeuge klappen dafür nicht ein. Tests: 477 (9 neu). In der laufenden App unter Linux mit der Maus geprüft, das
Gefühl beim Reiben mit dem Stift zeigt erst das Surface.

Gemessen mit `erase_profile` (volle Seite, 1.728 Striche, 80 pt Radius, im Container): schlechtester Frame 4,9 ms beim
Teilradieren, 2,7 ms bei ganzen Strichen. Der größte Kreis bleibt damit unter den 8,3 ms eines 120-Hz-Bilds.

## Durchsicht 24.12.: Anzeigefehler in Menüs, Fenstern und Leisten

**Kurz:** Jedes Menü, jedes Fenster und jedes Werkzeug in der laufenden App geöffnet und angesehen: hell und dunkel,
1440 bis 456 Punkte breit, Hochformat 912 × 1368, 200 % Skalierung, Maus und nachgestellte Berührung. Behoben sind
die Punkte unten (je Fix ein Commit). Dateiformat unverändert. Tests: 468 (18 neu). Geprüft unter Linux, **auf dem
Surface mit Stift und Finger noch nicht.**

### Behoben (mit Ursache)

| Fehler | Ursache | Testen |
|---|---|---|
| Leere Kästchen statt Pfeilen, Haken und Abspielsymbolen | Die Schriften enthielten diese Zeichen nicht | „⋯“ → „Lernen“, Strich-Replay, Messen |
| Lange Menüs ragten aus dem Fenster, Text klebte am Rand, Hinweise hatten große Lücken | egui begrenzt Menüs nicht in der Höhe, gibt 2 Punkte Rand und setzt Menütext im Blocksatz | „⋯“ und Seiten-Menü in einem niedrigen Fenster öffnen |
| Inhalt schien durch Menüs und Leisten | Flächen waren leicht durchsichtig | Menü über einer beschriebenen Seite öffnen |
| Manche Menüs und Fenster öffneten zu klein und sprangen | Der Rollbereich merkte sich die Höhe der vorigen Öffnung | „Koordinaten, Funktion, Tabelle …“, zwischen den Reitern wechseln |
| Knöpfe der Werkzeugleiste lagen übereinander | Bei wenig Breite wurde nichts ausgeblendet | Fenster schmal ziehen: Überzähliges steht oben im „⋯“-Menü |
| Leisten am unteren Rand verdeckten sich | Jede hatte einen festen Platz | Messen, Zoom-Box und Suche zusammen öffnen |
| Lange Dateinamen schoben die Tabs aus dem Bild | Titel waren unbegrenzt breit | Mehrere PDFs mit langen Namen öffnen; Mausrad über den Tabs |
| Bibliothek: Namen lagen auf dem Datum, Knöpfe auf dem Ordnerpfad | Namen durften beliebig viele Zeilen haben, die Kopfzeile brach nicht um | Notiz mit langem Namen, Unterordner, schmales Fenster |
| Seitenleiste schnitt Knöpfe ab; beim Auswählen rutschten die Vorschauen weg | Zu wenig Platz; Leiste erschien erst mit der ersten Auswahl | „Auswählen“ antippen, Seiten anhaken |
| Finger-Menü: Einträge liefen über den Rand | Menü war schmaler als die längsten Texte | Mit dem Finger lange auf eine Auswahl drücken |
| Textfeld ging beim Loslassen wieder zu, Text dunkel auf dunkel | egui nimmt nach einem Klick auf die Fläche den Fokus weg; Schreibmarke hatte die Designfarbe | Textwerkzeug, auf die Seite tippen, schreiben |
| PDF-Suche: erst ins Feld klicken, Treffer blieben nach dem Schließen stehen | Fokus und Trefferliste wurden nicht gesetzt | Strg+F, tippen, Esc |
| Farbwähler änderte Farben schon beim Öffnen und war englisch | Rundung im egui-Farbwähler | „+“ neben den Farben, wieder schließen |
| Zahlenfelder nahmen kein Komma an | egui kennt nur den Punkt | Liniendicke „1,5“ eintippen |
| Rechnung: Schriftgröße ließ sich nicht eintippen | Das Ausdruck-Feld holte sich den Fokus zurück | „⋯“ → „Rechnen …“, Schriftgröße antippen |
| Lineal: Winkel und Drehknopf lagen auf der Skala | Feste Plätze ohne Rücksicht auf die Zahlen | Lineal einblenden und drehen |
| Esc schloss manche Rückfragen nicht | Nicht abgefragt | Neue Notiz beschreiben, Tab schließen, Esc |
| Kleineres | Regler-Füllung ragte heraus, Rot und Grün im dunklen Design schlecht lesbar, Zeichenhilfen-Menü sprang beim Umschalten, Vorschlag beim neuen Ordner musste erst gelöscht werden, Auswahl-Menü blieb hinter der Sticker-Vorschau offen, „1 Einträge“ | – |

## Durchsicht 22.12.: Fehler und Ruckler

**Kurz:** Kompletter Code noch einmal gelesen, Schwerpunkt Datensicherheit. Behoben sind die Punkte unten (je Fix ein
Commit). Design und Dateiformat sind unverändert. Neue Tests: 12 (jetzt 450). Zusätzlich unter Linux in der laufenden
App geprüft (Maus statt Stift): PDF beschreiben, sofort beenden und neu starten; Absturz mitten im Schreiben; Tab bei
fremd geänderter Datei schließen; große Auswahl ziehen. **Auf dem Surface mit Stift noch nicht geprüft.**

### Behoben (mit Ursache)

| Fehler | Ursache | Testen |
|---|---|---|
| Autosave kam bei Dauerschreiben nie | Die 30 s (PDF 120 s) zählten ab der letzten Änderung, jeder Strich setzte sie zurück | 1 min ohne Pause schreiben, Änderungszeit der Datei ansehen |
| Absturzschutz konnte unbrauchbar werden | Autosave speicherte mitten im Ziehen einer Auswahl, das Journal passte dann nicht mehr zur Datei | Auswahl länger als 30 s ziehen, danach normal weiterarbeiten |
| Absturzschutz nach einem Schreibfehler für die ganze Sitzung aus | Journal wurde nie neu angelegt | nur per Test |
| Falsche Meldung „in einem anderen Programm geändert“ nach dem Beenden | Der Dateistand vom letzten Speichern kam nicht mehr in die Einstellungen | PDF beschreiben, sofort Fenster schließen, neu starten |
| Änderungen nach dem Schließen eines Tabs nicht mehr erreichbar | War Speichern blockiert (Datei fremd geändert, schreibgeschützt), blieb nur das Journal, das nicht mehr passte. Jetzt entsteht eine Kopie im Speicherordner, die Meldung nennt den Ort | Schreibgeschützt geöffnete Datei beschreiben, Tab schließen |
| Gesperrte Datei in einem anderen Tab wurde nie erneut gespeichert | Autosave sah nur den aktiven Tab | – |
| Umbenennen/Verschieben/Papierkorb während des Speicherns: falscher Konflikt | Der Auftrag lief noch auf den alten Pfad | Notiz ändern, sofort in der Bibliothek umbenennen |
| ZIP-Sicherung konnte den alten Stand enthalten | Packen begann vor dem Ende des Speicherns | Schreiben, sofort „Als ZIP sichern“ |
| Stift schrieb hinter Rückfragen | Drei Dialoge fehlten in der Liste, die den Stift auf Maus umschaltet | Entwurf schließen, Dialog mit dem Stift bedienen |
| Schwärzung war im SVG- und Anmerkungs-Export umgehbar | SVG enthielt die Striche und das PDF-Bild darunter, TXT/CSV/Markdown den markierten Text | Markierten Text schwärzen, Seite als SVG und Anmerkungen als TXT exportieren |
| Handyfotos lagen quer | Drehung steht in EXIF und wurde ignoriert (gilt für neu eingefügte Bilder) | Hochkantfoto vom Handy einfügen |
| Kleineres | Drucken öffnete nach einem Fehler das alte PDF; `Name.original.pdf` konnte halb geschrieben bleiben; „Wiederholen“ mitten im Strich; gelöschter Entwurf tauchte wieder auf | – |

### Messungen

`cargo run --release -p ink-format --example kernzeiten` (4 Kerne, Linux):

| Operation | vorher | nachher |
|---|---|---|
| 400 Striche ziehen, Netz je Frame | 9,1 ms | 3,0 ms |
| 50 Striche ziehen, Netz je Frame | 1,1 ms | 0,8 ms |
| Seite erstmals aufbauen | 8,1 ms | 2,8 ms |

Beim Ziehen mit dem Stift wird außerdem nur noch die letzte Position je Frame berechnet. PDF-Kacheln, die gerade
gerendert werden, werden nicht noch einmal angefordert. Bildtexturen sind auf 512 MB begrenzt.

### Danach: Laden im Hintergrund und schmale Werkzeugleiste

| Änderung | Vorher | Testen |
|---|---|---|
| Notizen und PDFs öffnen, ohne dass die App steht | 167 MB mit Notizen: 1,0 s Stillstand (Linux, ohne Datenträger) | Große PDF öffnen, währenddessen in einer anderen Notiz weiterschreiben: Der neue Tab erscheint erst, wenn der Strich fertig ist |
| Bilder einfügen, ohne dass die App steht | Foto mit 48 Megapixeln, hochkant: 1,9 s Stillstand, jetzt höchstens 0,08 s | Großes Handyfoto einfügen, sofort weiterschreiben; noch einmal einfügen und den Tab sofort schließen: Das Bild ist nach dem Öffnen da |
| Auswahl-Aktionen im Menü „Auswahl“, wenn sie rechts nicht mehr hinpassen (Lucas Entscheidung) | Knöpfe lagen übereinander | Fenster schmal ziehen, etwas mit dem Lasso auswählen; im breiten Fenster ist alles wie bisher |

In der laufenden App unter Linux mit der Maus geprüft (300-MB-PDF, 48-Megapixel-Foto, 1200 px breites Fenster). Der
Aufruf „Bild einfügen“ lief dabei über eine Testtaste, nicht über Dateidialog oder Zwischenablage.
Messung Öffnen: `cargo run --release -p ink-pdf --example oeffnen`.

### Geprüft, nicht geändert

- Miniaturen der Seitenleiste: Netze sind gecacht und nur sichtbare Seiten werden gezeichnet; kein Anlass gefunden.
- „PDF importieren“ in eine Notiz und das Öffnen der letzten Tabs beim Start laufen weiter im UI-Thread.

## Auftrag 16.12. abends: Teil A (Fixes) und Teil B (neue Funktionen) – Stand 19.12.

**Kurz:** Teil A ist komplett, von Teil B ist alles fertig bis auf drei bewusst eingeschränkte Punkte (unten).
Jede Funktion und jeder Fix ist einzeln committet und auf `main` gepusht (bis `ce3a6a0`). Nach jedem Schritt liefen
Build, `cargo test` (alle Crates) und `cargo clippy -D warnings` für Linux und das Windows-Ziel grün. Das Design ist
unverändert; neue Bedienelemente stecken in den vorhandenen Menüs (⋯-Menü, Langdruck-Menü, Stift-Popover,
Lineal-Knopf, Seitenmenü, Einstellungen). Alte Dateien laden weiter (Format bleibt v4, neue Felder sind optional).
Entscheidungen stehen in DECISIONS.md, die Reihenfolge von Teil B in docs/PLAN.md Abschnitt 12.

### Teil A – Fixes

| Fix | Was jetzt passiert | Testen |
|---|---|---|
| A1 Snipping Tool | Eigene Bildschirmfoto-Funktion entfernt. Knopf (gestrichelter Rahmen) neben der Sticker-Ablage startet das Windows-Snipping-Tool, App bleibt offen. Bild wird beim Zurückkehren an der sichtbaren Stelle eingefügt (volle Auflösung), Abbrechen = nichts. Abschaltbar in Einstellungen. | Knopf → Bereich wählen → zurück zur App; einmal abbrechen. |
| A2 Sticker unvollständig | **Ursache:** Das Lasso zählte bei Strichen die *Punkte* im Lasso (Schwelle 60 %). Gitter- und Achsenlinien des Koordinatensystems haben nur zwei Punkte; lag ein Endpunkt knapp draußen, fiel die ganze Linie raus – bei Sticker, Kopieren, Ausschneiden, Duplizieren. Jetzt zählt der Längenanteil. Vorschau-Dialog vor dem Speichern; Sticker-Vorschau zeigt jetzt alle Textzeilen, Haftnotizen, Klebeband und echte Bilder. | Koordinatensystem knapp einkreisen → Als Sticker speichern → Vorschau → einfügen. |
| A3 Seitentaste | Loslassen = sofort zurück zum Stift; Aufsetzen neben der Auswahl hebt sie auf und schreibt im selben Strich; auf der Auswahl verschiebt. | Einkreisen mit Taste, loslassen, daneben schreiben. |
| A4 Menüs | Offene Menüs schließen, wenn Stift/Finger daneben aufsetzt; der Strich wird gleich gezeichnet (Einstellung „Neben einem offenen Menü gleich schreiben“). Esc schließt. Menüs sind mit dem Stift bedienbar. | Stiftdicke-Popover offen lassen, daneben schreiben. |
| A5 Langdruck-Menü | Symbolzeile oben, Rest darunter bzw. unter „Mehr“, bleibt im Bildschirm, in den Einstellungen anpassbar. Leere Fläche: Einfügen, Bild, Textfeld, Haftnotiz, Form, Tabelle, Formel, Koordinatensystem, Legende, Stempel/Unterschrift, Schwärzen, Messen, Alles auswählen. Seite (unter „Seite N …“): davor/danach, duplizieren, löschen, drehen, Vorlage, Papierfarbe, in anderes Dokument, Lesezeichen, markieren, Export. Auswahl: Kopieren … Deckkraft, Vordergrund/Hintergrund, Gruppieren/Aufheben, Sticker, Link, Schwärzen. | Langdruck an allen vier Rändern, Gruppe bilden und antippen. |
| A6 Ruckler/Bugs | siehe Bugliste | |

**A6 Messungen** (100 Seiten × 400 Striche, `cargo run --release -p ink-format --example kernzeiten`):

| Operation | vorher | nachher |
|---|---|---|
| Dokument-Kopie fürs Autosave (UI-Thread) | 33,2 ms | 0,001 ms (Copy-on-write-Seiten) |
| Text zeichnen pro Frame | alle Seiten | nur sichtbare |
| Lasso ganze Seite / Kopieren / Einfügen | 0,31 / 0,04 / 0,18 ms | unverändert |
| CPU im Leerlauf | 0 | 0 |

### Gefundene und behobene Bugs (mit Ursache)

1. **Sticker/Kopieren nur halb** (A2): Lasso zählte Punkte statt Strichlänge.
2. **Durchstreichen löschte falsch:** gleiche Ursache in `scribble::covered_strokes` (dicht abgetastete Enden zählten zu viel, Zwei-Punkt-Linien zu wenig).
3. **Hänger bei jedem Autosave (~33 ms):** volle `doc.clone()` im UI-Thread → Seiten als Copy-on-write.
4. **Antippen/Pipette trafen das falsche Element:** Suche nach Listenreihenfolge statt Zeichenreihenfolge (Bild unter Strich unter Text).
5. **Klebeband umfärben ohne Wirkung:** nur `color` geändert, sichtbar ist `fill`.
6. **Arbeit pro Frame wuchs mit dem Dokument:** Text aller Seiten wurde jedes Frame verarbeitet.
7. **Endlos-Seite schrieb jedes Frame:** Wachstumsprüfung mit Schreibzugriff.
8. **Einstellungen wurden mitten im Strich gespeichert** (synchrones Schreiben ~0,8 s nach Farbwechsel) → wartet bis zum Abheben.
9. **Zwei-Finger-Drehen rastete nie ein,** Stift-Drehen uneinheitlich → gemeinsames 15°-Einrasten über die ganze Geste.
10. Mehrere Kompilier-/Testfehler beim Zusammenführen paralleler Arbeit (fehlende neue Felder in Struct-Literalen, Seitenlayout-Funktion nur im Testbau) – vor dem Push behoben.

### Teil B – neue Funktionen

| Paket | Fertig | Wo / wie testen |
|---|---|---|
| Stifte und Linien | Strichstile (gestrichelt, gepunktet, Strich-Punkt), Linienenden (Pfeil, Doppelpfeil, Punkt, Querstrich), Gerade-Linie-Stift, Füllung + Schraffur für erkannte Formen, Handschrift-Hilfslinie, Handschrift aufräumen (Lasso-Knopf, Rückgängig holt Original), Kurven mit Stützpunkten, Zoom-Box | Stift-Popover; Zoom-Box im ⋯-Menü |
| Zeichenhilfen und Messen | 15°-Einrasten, Geodreieck, Winkelmesser, Zirkel (Lineal-Knopf erneut antippen), Messwerkzeug mit Kalibrierung (1:n oder bekannte Strecke) für Länge/Fläche/Winkel mit Beschriftung, Legenden | Lineal-Knopf; Langdruck → Messen / Legende |
| PDF-Werkzeuge | Text auswählen/kopieren/markieren/unter-, durch-, wellig unterstreichen (Knopf „PDF-Text“), Gesten-Modus (Unterstreichen/Einkreisen markiert, Rechteck/L kopiert Bereich als Bild), 1/2/4 Seiten nebeneinander, schwebendes zweites Dokument, Seitenschieber, Annotationsliste, Export TXT/CSV/Markdown, Schwärzen (beim Export wirklich entfernt), Stempel + gespeicherte Unterschrift, externe Links, Export eingebrannt oder als bearbeitbare PDF-Anmerkungen | PDF öffnen; Seitenleiste „Anmerkungen“; Exportieren-Menü |
| Lernen | Abdeckstift mit Richtig/Falsch-Statistik je Dokument, Strich-Replay mit Tempo | Lernmodus; ⋯-Menü |
| Vorlagen und Elemente | Papier Hexagonal, Isometrisch, Logarithmisch, Smith (Noten/Millimeter gab es), eigene Vorlagen (Abstand, Farben, Ränder), Markup-Bibliothek auf mehrere Seiten, schnelles Diagramm (Pfeil-Knöpfe an einer Form), Bilder frei zuschneiden / 90° drehen / Hintergrund entfernen, SVG-Export | Seitenmenü; Sticker-Ablage „Auf Seiten“; Bild-Menü; Exportieren |
| Bedienung | Stift-/Maustasten frei belegen (Werkzeug, Farbe, Aktion), GPL-Paletten import/export, Anheften in der Bibliothek, farbige Lesezeichen mit Inhaltsverzeichnis, Werkzeugleisten-Profile Hoch/Quer mit Wechsel beim Drehen | Einstellungen → Stift / Oberfläche; Bibliothek-Kachelmenü |

### Bewusst eingeschränkt / übersprungen

- **Schreiben im schwebenden Dokument:** Der Stift kommt nativ (WM_POINTER) nur auf der Hauptfläche an; im Fenster wäre er eine Maus ohne Druck. Ersatz: „Tauschen“ holt es in die Hauptansicht.
- **Füllung** wirkt nur auf beim Halten erkannte Formen, nicht nachträglich auf beliebige Auswahl.
- **Bearbeitbarer PDF-Export:** gestrichelte Linien, Pfeile, Füllungen, Bilder bleiben eingebrannt; nur Striche, Markierungen, Text werden echte Anmerkungen. FreeText kann Sonderzeichen außerhalb WinAnsi nicht darstellen.
- Annotationsliste springt zur Seite, nicht zur genauen Höhe. Legenden-Zeiger hängt nicht fest am Feld (gruppiert, bewegt sich aber mit der Gruppe).

### Als Nächstes

1. Surface-Build und Lucas Praxistest (vor allem Stift + Menüs + Langdruck, Schreiben flüssig?).
2. Offene Ruckler-Kandidaten aus A6: Datei öffnen und Bild einfügen laufen noch im UI-Thread; großes Lasso-Ziehen baut Netze je Frame neu; Seitenleisten-Miniaturen ohne Textur-Cache.
3. Schreiben im schwebenden Dokument, Füllung für beliebige Auswahl.

---

## Nachtauftrag 16.12.2026

## Morgen-Zusammenfassung

**Kurz:** Teil 1 (Design) ist fertig, von Teil 2 sind die Meilensteine M9 bis M13 komplett, M14 begonnen
(Schaltzeichen) und aus M15 drei Funktionen fertig (Platz einfügen, Seiten zwischen Dokumenten kopieren,
Seitentitel mit Inhaltsverzeichnis). Jede Funktion ist einzeln committet und auf `main` gepusht; nach jedem Commit liefen
`cargo build --release`, `cargo test` (alle Crates) und `cargo clippy` (Linux und Windows-Ziel, `-D warnings`) grün.
Schreiben und Radieren wurden nicht angefasst (nur der Radierer bekam einen Filter, eine Abfrage je getroffenem Strich).

**Wichtig vor dem Testen auf dem Surface:**
1. Die Remote-Control-Sitzung auf dem Surface habe ich gleich zu Beginn gestoppt, weil sie denselben Auftrag
   parallel bearbeiten wollte (siehe DECISIONS.md). Falls sie in `Dokumente\Schreibapp` schon lokale Commits
   gemacht hat, klappt `git merge --ff-only origin/main` dort nicht. Dann: `git status` / `git log` prüfen und
   im Zweifel `git reset --hard origin/main` (nur wenn dort nichts Eigenes liegt).
2. Seit M8 ist nichts mehr auf dem Surface gebaut. Bauen wie gehabt: `git merge --ff-only origin/main`,
   `cargo build --release`, Exe in `target\release\schreibapp.exe` (läuft die alte App noch, alte Exe umbenennen).
3. Commit ac08bc7 (Einstellungen exportieren) hatte einen Clippy-Fehler nur im Testcode, weil meine Prüfkette
   damals einen Fehler nicht als Abbruch erkannt hat; f63f3a8 behebt ihn direkt danach. Seitdem prüft ein
   Skript hart auf Fehler. `main` war bei jedem Commit baubar.

**So testest du (Kurzfassung, Details je Punkt unten unter „Fertig“):**
- Design: App starten → helles, ruhigeres Design, schwebende Werkzeugleiste; ⋯ → Einstellungen →
  Hell/Dunkel, Akzentfarbe, schwebende Leiste, Animationen.
- Stifte: Farben/Stifte wechseln → „Zuletzt verwendet“ im Farb-Popover; Stift über der Seite schweben lassen →
  Vorschau-Punkt; Textmarker-Popover → „Automatisch gerade“.
- ⋯ → Fokusmodus (F11), ⋯ → Befehl suchen (Strg+K), ⋯ → Prüfungs-Timer, ⋯ → Lernen (Haftnotiz, Klebeband).
- ⋯ → „Koordinaten, Funktion, Tabelle, Logik …“: Reiter Koordinaten (kartesisch/polar/log, Re/Im),
  Funktion (z. B. `sin(x)`, `1/x`, `tan(x)`), Logik (z. B. `Y = A·B + !C`, drei Darstellungen),
  Schaltzeichen, Rechnung (z. B. `2·sin(pi/6) + sqrt(16)`).
- Radierer-Popover → Erfasst; Lasso-Symbol zweimal → Rechteck/Filter; Farb-„+“ → Pipette.
- Lasso-Auswahl → Klebeband-Symbol → zum Aufdecken antippen.
- Menü „Seite“ → Markieren; Seitenleiste → Filter.
- ⋯ → Exportieren: Seitenbereich, JPG, Drucken.
- Bibliothek: Rechtsklick auf Kachel → Farbe/Tags/Ältere Versionen; „Als ZIP sichern …“.

**Nicht geschafft / bewusst zurückgestellt** (Gründe in „Fehlgeschlagen / übersprungen“):
M14 Rest (gefüllte Formen, einrastende Verbinder), M15 (Ebenen, Inhaltsverzeichnis, Links, Split-View),
M16 (PDF-Bearbeitung), M17 Audio, M18 Handschrifterkennung/OCR.

**Nächste Schritte (Vorschlag):** auf dem Surface bauen und testen, Feedback zu Design und Bedienung
sammeln, dann M14 (gefüllte Formen + Verbinder) und M15 (Ebenen, Inhaltsverzeichnis).

## Fertig
- Teil 1: Design modernisiert (siehe DECISIONS.md).
- M9.1 Zuletzt verwendete Farben und Stifte (Farb-Popover „Zuletzt verwendet“, Stift-Popover „Zuletzt benutzt“).
- M9.2 Stift-Vorschau beim Schweben (abschaltbar unter Einstellungen → Stift).
- M9.3 Textmarker automatisch gerade (Stift-Popover des Textmarkers, Standard aus).
- M9.4 Fokusmodus (⋯-Menü oder F11; Esc oder Symbol rechts beendet).
- M9.5 Leistungsanzeige (Einstellungen → Stift): FPS, Rechenzeit je Frame, Eingabe→Frame-Latenz, Arbeitsspeicher. Dabei die vorher fehlende Checkbox für die Stift-Vorschau nachgetragen.
- M9.6 Bibliothek sortieren (Name, zuletzt geändert, zuletzt geöffnet; Auswahl neben „Backups“).
- M9.7 Einstellungen exportieren/importieren (Einstellungen-Dialog unten links; Ordner, offene Tabs und Verlauf bleiben gerätespezifisch).
- M10.1 Rechen-Kern + Taschenrechner (⋯ → Rechnen … oder Element einfügen → Rechnung): Ausdruck mit Funktionen/Konstanten, Ergebnis live, Einfügen als Textfeld „Ausdruck = Ergebnis“.
- M10.2 Funktionsplotter (Element einfügen → Funktion): bis zu 6 Funktionen mit Farben, Polstellen/Lücken werden unterbrochen, Ergebnis sind normale Striche.
- M10.3 Logik (Element einfügen → Logik): Wahrheitstabelle, KV-Diagramm (1–4 Variablen), Zeitdiagramm aus einem booleschen Ausdruck wie „Y = A·B + !C“.
- M10.4 Koordinatensysteme: Polar, Logarithmenpapier (einfach/doppelt), Achsennamen mit Einheiten, Komplexe Ebene (Re/Im).
- M11.1 Selektiver Radierer (Radierer-Popover → Erfasst: Alles / Nur Schrift / Nur Textmarker).
- M11.2 Lasso als Rechteck und mit Filter (Lasso-Symbol erneut antippen: Freihand/Rechteck, Erfasst: Alles/Schrift/Textmarker/Text/Bilder).
- M11.3 Pipette (Farb-Popover „+“ → Pipette, dann auf Strich/Text/Bild tippen; Esc bricht ab).
- M11.4 Befehlspalette (Strg+K oder ⋯ → Befehl suchen …).
- M12.1 Seiten markieren (Menü „Seite“ → Markieren oder Rechtsklick auf Miniatur) und Seitenleisten-Filter.
- M12.2 Prüfungs-Timer (⋯ → Prüfungs-Timer; Anzeige rechts in der Leiste, antippen für Pause/+5 min/Beenden).
- M12.3 Klebeband + Lernmodus (Lasso-Auswahl → Klebeband-Symbol; antippen deckt auf; ⋯ → Lernen → Alle zudecken/aufdecken).
- M12.4 Haftnotizen (⋯ → Lernen → Farbe wählen; Text mit dem Text-Werkzeug bearbeiten).
- M13.1 Export: Seitenbereich als PDF (z. B. „1-3, 5“) und Seite als JPG (⋯ → Exportieren).
- M13.2 Notizordner als ZIP sichern (Bibliothek → „Als ZIP sichern …“, ohne automatische Backups).
- M13.3 Ordnerfarben und Tags (Rechtsklick auf Kachel; Tag-Filter neben „Sortieren“).
- M13.4 Drucken (⋯ → Exportieren → Drucken …: öffnet PDF im Standardprogramm, dort Strg+P).
- M13.5 Versionsverlauf (Bibliothek → Rechtsklick auf Notiz → Ältere Versionen …, „Als Kopie öffnen“).
- M14.1 Schaltzeichen (Element einfügen → Schaltzeichen: 22 Bauteile, Bezeichnung, senkrecht, Raster).
- M15.1 Platz einfügen (Lasso antippen → „Platz einfügen“; auf die Seite tippen und nach unten ziehen: alles darunter rückt mit, Rückgängig möglich).
- M15.2 Seiten zwischen Dokumenten kopieren (Seitenmenü „Seite kopieren“ → anderen Tab öffnen → „Kopierte Seite einfügen“; auch im Rechtsklick der Seitenleiste und für mehrere ausgewählte Seiten; Bilder und PDF-Hintergründe werden mitkopiert).
- M15.3 Seitentitel und Inhaltsverzeichnis (Seitenmenü: Titel-Feld neben „Seite x von n“; Seitenleiste zeigt den Titel unter der Miniatur; Knopf „Inhalt“ in der Seitenleiste springt zu Seiten mit Titel; rückgängig machbar, im Format v3 als optionales Feld).

## Speichern am Ursprungsort (16.12. morgens)

- Notizen und PDFs werden dort gespeichert, wo sie herkommen; PDFs bekommen die Notizen sichtbar hinein und bleiben in der App bearbeitbar (Details und Entscheidungen in DECISIONS.md, letzter Abschnitt).
- Testen: siehe Zusammenfassung im Thread bzw. README.

## Offen
- Bei sehr großen Dokumenten kopiert Autosave das Dokument im UI-Thread (~10 ms bei 960 000 Punkten). Später: Seiten per Arc teilen.
- M14 Rest: Formen mit Füllung/Rahmen/Text, Blockschaltbild/Zustandsdiagramm, Verbinder, Einrasten/Hilfslinien.
- M15 Rest: Ebenen, interne Links, Papiervorlage aus Bild/PDF, Split-View, Handschrift ausrichten.
- M16 PDFs, M17 Audio, M18 Erkennung (siehe docs/PLAN.md, Abschnitt 11).

## Fehlgeschlagen / übersprungen
- Nichts ist fehlgeschlagen oder zurückgesetzt worden.
- Gefüllte Formen (M14): Striche können nicht gefüllt werden; dafür braucht es ein neues Element im Dateiformat
  (v4) und einen eigenen Füll-Renderer – zu groß für die Nacht ohne Test auf dem Surface. Zurückgestellt.
- Audio (M17): braucht Mikrofon-Zugriff und eine Audio-Bibliothek (cpal) sowie Tests mit echter Hardware –
  nachts nicht sinnvoll prüfbar. Zurückgestellt.
- Erkennung (M18): lokale Handschrift-/Formel-Erkennung bräuchte ein ONNX-Modell (ort/tract) plus Modelldatei
  von mehreren MB; ein passendes freies, offline nutzbares Modell für deutsche Handschrift habe ich nicht
  verifizieren können. Nur geplant, nicht umgesetzt.
- Bekannte Kleinigkeiten: Beim Bearbeiten einer Haftnotiz mit dem Text-Werkzeug fehlt währenddessen der
  farbige Hintergrund (erscheint nach dem Bestätigen wieder). Die Werkzeugleiste ist bei Lasso-Auswahl unter
  ca. 1200 px Breite sehr voll.

## Performance bei viel Handschrift (16.12., Lucas Frage)

Messung mit `cargo run --release -p ink-pdf --example viel_schrift` (30 Seiten × 800 Striche × 40 Punkte = 960 000 Punkte):

| | vorher | nachher |
|---|---|---|
| Seite erstmals aufbauen | 14 ms | 14 ms |
| Neuer Strich (schlechtester Frame) | 1,2 ms | 1,2 ms |
| Radier-Frame (schlechtester) | 0,7 ms | 0,7 ms |
| .snote schreiben / laden | 0,8 s / 0,4 s | unverändert |
| PDF mit Notizen schreiben | 11,3 s, 99,5 MB | 4,1 s, 33,3 MB |

- PDF-Striche: ein vereinfachter Umriss je Strich (Douglas-Peucker, Toleranz 0,1 pt, Gehrung an flachen Knicken, Kreise nur an Enden und spitzen Ecken) statt Kreis + Viereck je Punkt.
- Autosave für PDFs: 8 s Leerlauf / spätestens 120 s (Notizen weiter 2 s / 30 s). Strg+S speichert sofort, das Journal sichert vorher.

## Öffnen, Sperren, kleinere Dateien (16.12., Lucas Vorgabe)

1. Keine Doppelbearbeitung (f573e71): gleiche Datei → Tab-Wechsel; Single-Instance; offene Dateien für andere Programme nur lesbar; fremd gesperrte Datei → schreibgeschützt oder als Kopie öffnen.
2. Öffnen aus dem Explorer (a32a2d9): Startparameter (auch mehrere), Übergabe an die laufende App, Dateizuordnung als Einstellung (nur HKCU, entfernbar).
3. Kleinere Dateien: Format 4 (bitgenau), PDF-Notizen als Erweiterung hinter dem unveränderten Original, JPEGs im Export unverändert, Export-Option „Bilder verkleinern“.

Messung (`cargo run --release -p ink-pdf --example dateigroesse -- <pdf>`):

| | vorher | nachher |
|---|---|---|
| Mitschrift 30 Seiten, 12 000 Striche, 474 000 Punkte (.snote) | 8,14 MB | 4,08 MB |
| Speichern / Laden dieser Mitschrift | 0,71 s / 0,25 s | 0,26 s / 0,06 s |
| Vorlesungs-PDF 11,66 MB (80 Seiten, 40 Fotos) + 6 000 Striche auf 20 Seiten | 28,55 MB | 16,11 MB |
| davon Zuwachs durch die Notizen | 16,89 MB | 4,45 MB |
