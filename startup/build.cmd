@echo off
rem build.cmd [pc] [verbose]: builds startup.dll for the Xbox One, or for this PC, to test it
setlocal
cd /d "%~dp0"
call "%~dp0..\poc\vcbin.cmd"
set "SYSTEM=kernelx"
set "DEFINES="
if "%~1"=="pc" (set "SYSTEM=kernel32" & set "DEFINES=/DPC /DSTORAGE=L\"Storage\\\\Partition1\"" & shift)
if "%~1"=="verbose" set "DEFINES=%DEFINES% /DVERBOSE"
set "OUT=%~dp0..\work\startup\%SYSTEM%"
if not exist "%OUT%" mkdir "%OUT%"
"%B%\lib.exe" /nologo /name:%SYSTEM%.dll /def:system.def /machine:x64 "/out:%OUT%\system.lib" >nul || exit /b 1
"%B%\cl.exe" /nologo /c /O1 /W4 /GS- /Zl "/DSYSTEM=L\"%SYSTEM%.dll\"" %DEFINES% "/Fo%OUT%\startup.obj" startup.c || exit /b 1
"%B%\link.exe" /nologo /dll /machine:x64 /nodefaultlib /entry:DllMain /subsystem:windows,6.00 /dynamicbase /nxcompat /highentropyva /opt:ref "/out:%OUT%\startup.dll" "%OUT%\startup.obj" "%OUT%\system.lib" >nul || exit /b 1
