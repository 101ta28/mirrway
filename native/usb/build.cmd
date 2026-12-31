@echo off
setlocal
set "REVISION="
set "VSROOT="
cd /d "%~dp0..\.."
for /f "delims=" %%i in ('git -C target/Mirract rev-parse HEAD') do set "REVISION=%%i"
if not "%REVISION%"=="502a165041a86699117129d0f2e15abf1a5dd808" exit /b 1
git -C target/Mirract diff --exit-code HEAD -- src third_party || exit /b 1
for /f "usebackq tokens=*" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSROOT=%%i"
call "%VSROOT%\VC\Auxiliary\Build\vcvars64.bat" || exit /b 1
set "PATH=%CD%\target\msys64\ucrt64\bin;%PATH%"
cmake -S native/usb -B target/usb-build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_CXX_COMPILER=cl || exit /b 1
cmake --build target/usb-build --parallel 3
