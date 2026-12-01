@echo off
setlocal
set CSC=C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe
set WPF=C:\Windows\Microsoft.NET\Framework64\v4.0.30319\WPF

if not exist "%CSC%" (
    echo [ERROR] csc.exe not found at %CSC%
    exit /b 1
)

"%CSC%" /nologo /target:winexe /optimize+ /out:"%~dp0RtssHoverMonitor.exe" ^
    /reference:"%WPF%\PresentationCore.dll" ^
    /reference:"%WPF%\PresentationFramework.dll" ^
    /reference:"%WPF%\WindowsBase.dll" ^
    /reference:"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\System.Xaml.dll" ^
    /reference:"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\System.Windows.Forms.dll" ^
    /reference:"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\System.Drawing.dll" ^
    "%~dp0src\Program.cs" "%~dp0src\RtssReader.cs" "%~dp0src\NativeMonitor.cs" "%~dp0src\MainWindow.cs"

if %errorlevel% neq 0 (
    echo [ERROR] Build failed.
    exit /b %errorlevel%
)

echo [OK] Built %~dp0RtssHoverMonitor.exe
