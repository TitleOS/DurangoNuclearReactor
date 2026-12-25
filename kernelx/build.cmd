@echo off
rem build.cmd: builds kernelx.dll for the Windows emulator into work\kernelx. See kernelx.c.
setlocal
cd /d "%~dp0"
call "%~dp0..\poc\vcbin.cmd"
set "OUT=%~dp0..\work\kernelx"
if not exist "%OUT%" mkdir "%OUT%"
rem The copy shaders come out of VGPUDX12.dll. Delete shaders.h after a change to patch_shaders.py
if not defined FUELROD_DIR set "FUELROD_DIR=%~dp0..\.."
if not exist shaders.h (py -3 -I patch_shaders.py "%FUELROD_DIR%\FuelRod-Sideload-OG-PC\VGPUDX12.dll" shaders.h || exit /b 1)
py -3 -I edram_shaders.py "%OUT%\edram_hdr.h" || exit /b 1
rem The code links against KERNELBASE: next to a KERNEL32 import library, link writes no KERNEL32 forwarders
"%B%\lib.exe" /nologo /name:KERNELBASE.dll /def:system.def /machine:x64 "/out:%OUT%\system.lib" >nul || exit /b 1
"%B%\cl.exe" /nologo /c /O1 /W4 /GS- /Zl "/Fo%OUT%\kernelx.obj" kernelx.c || exit /b 1
"%B%\link.exe" /nologo /dll /machine:x64 /nodefaultlib /entry:DllMain /subsystem:windows,6.00 /dynamicbase /nxcompat /highentropyva "/out:%OUT%\kernelx.dll" "%OUT%\kernelx.obj" "%OUT%\system.lib" || exit /b 1
py -3 -I add_forwarders.py "%OUT%\kernelx.dll" kernelx.def || exit /b 1
