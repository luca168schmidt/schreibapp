@echo off
rem Lädt die PDF-Bibliothek pdfium (bblanchon/pdfium-binaries, Apache-2.0/BSD)
rem und legt pdfium.dll nach vendor\pdfium\win-x64 (für Tests) sowie neben
rem die Exe in target\release und target\debug.
setlocal
cd /d "%~dp0.."
set URL=https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz
set DL=%TEMP%\pdfium-win-x64.tgz
set EX=%TEMP%\pdfium-win-x64
echo Lade %URL% ...
curl -fsSL -o "%DL%" "%URL%" || goto :fehler
if exist "%EX%" rmdir /s /q "%EX%"
mkdir "%EX%"
tar -xzf "%DL%" -C "%EX%" || goto :fehler
if not exist vendor\pdfium\win-x64 mkdir vendor\pdfium\win-x64
copy /y "%EX%\bin\pdfium.dll" vendor\pdfium\win-x64\ >nul || goto :fehler
copy /y "%EX%\LICENSE" vendor\pdfium\ >nul
for %%D in (target\release target\debug) do (
  if exist %%D copy /y "%EX%\bin\pdfium.dll" %%D\ >nul
)
type "%EX%\VERSION"
echo pdfium.dll bereit.
exit /b 0
:fehler
echo Fehler beim Laden von pdfium.
exit /b 1
