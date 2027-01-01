$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$envFile="$root\..\Lume-MiFi\toolchain\env.ps1"
if(Test-Path -LiteralPath $envFile){. $envFile}
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$out=Join-Path ([IO.Path]::GetTempPath()) ('LensPasteTest-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $out)
$flags=@('/nologo','/W4','/WX','/permissive-','/EHsc','/utf-8','/DWIN32','/D_WINDOWS','/DUNICODE','/D_UNICODE','/DWIN32_LEAN_AND_MEAN','/DNOMINMAX','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00','/std:c++17','/O1','/MT',"/I$native")
Push-Location -LiteralPath $out
try {
    $sources=@("$PSScriptRoot\preview.cpp","$native\platform\windows\widget_ui\widget_canvas.cpp",
        "$native\platform\windows\material\acrylic_background.cpp","$native\platform\windows\material\widget_material_runtime.cpp",
        "$native\platform\windows\wallpaper\static_image.cpp")
    & cl.exe @flags /MP3 "/Fe:$out\preview.exe" @sources @rust /link /OPT:REF /SUBSYSTEM:CONSOLE user32.lib gdi32.lib ole32.lib shcore.lib oleacc.lib oleaut32.lib uiautomationcore.lib d2d1.lib dwrite.lib windowscodecs.lib gdiplus.lib shell32.lib runtimeobject.lib windowsapp.lib uuid.lib
    if($LASTEXITCODE){throw 'Paste popup test compile failed'}
    & "$out\preview.exe" $PSScriptRoot
    if($LASTEXITCODE){throw 'Paste popup fixture failed'}
}finally{Pop-Location}
