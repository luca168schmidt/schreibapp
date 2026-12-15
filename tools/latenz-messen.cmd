@echo off
rem Startet die Schreibapp mit Latenz-Protokoll (Datei latenz-*.log neben der Exe).
set SCHREIBAPP_LATENZ=1
start "" "%~dp0..\target\release\schreibapp.exe"
