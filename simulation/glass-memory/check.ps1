$ErrorActionPreference='Stop'
$work=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$native=(Resolve-Path -LiteralPath "$work\Lumedesktop-1.1.7\native-rebuild").Path
if(Test-Path -LiteralPath "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"}
Push-Location -LiteralPath $PSScriptRoot
try {
    $options=@('/nologo','/std:c++17','/EHsc','/W4','/WX','/utf-8','/MT','/O2','/D_CRT_SECURE_NO_WARNINGS','/DUNICODE','/D_UNICODE','/DNOMINMAX','/DWIN32_LEAN_AND_MEAN','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00',"/I$native")
    & cl.exe @options /c /MP4 "$native\platform\windows\widget_ui\widget_canvas.cpp" "$native\platform\windows\widget_ui\native_widget_window.cpp" "$native\platform\windows\dock\dock_window.cpp" "$native\platform\windows\dock\launchpad_window.cpp"
    if($LASTEXITCODE){throw 'Native compilation failed'}
    & cl.exe @options .\check.cpp .\widget_canvas.obj /Fe:check.exe /link windowscodecs.lib ole32.lib uuid.lib dwrite.lib d2d1.lib gdiplus.lib user32.lib gdi32.lib psapi.lib
    if($LASTEXITCODE){throw 'Test compilation failed'}
    & .\check.exe
    if($LASTEXITCODE){throw 'Frame comparison failed'}
    foreach ($mode in 'legacy','direct'){
        & .\check.exe $mode
        if($LASTEXITCODE){throw "Memory run failed: $mode"}
    }
} finally { Pop-Location }
