$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
if(Test-Path -LiteralPath "..\toolchain\env.ps1"){. ..\toolchain\env.ps1} elseif(!(Get-Command cl.exe -ErrorAction SilentlyContinue)){throw "Use a Visual Studio x64 Developer PowerShell."}
$env:TEMP = $PSScriptRoot
$env:TMP = $PSScriptRoot
$native = (Resolve-Path '..\Lumedesktop-1.1.7\native-rebuild').Path
$library = (Resolve-Path '..\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release\lume-widget-ui.lib').Path
$source = Get-Content -LiteralPath "$native\apps\shell\mifi_session.cpp" -Raw -Encoding utf8
function Get-CardFragment([string]$start, [string]$end) {
    $first = $source.IndexOf($start, [StringComparison]::Ordinal)
    $last = $source.IndexOf($end, $first, [StringComparison]::Ordinal)
    if ($first -lt 0 -or $last -le $first) { throw "Missing source fragment $start" }
    return $source.Substring($first, $last-$first)
}
$helpers = Get-CardFragment 'void NewMessageBorder(' 'struct MifiSession::Impl'
$draw = Get-CardFragment '    void Draw(WidgetCanvas& c,float w,float h)' '    int At(float x,float y)'
$template = Get-Content -LiteralPath '.\render-card.in' -Encoding utf8 -Raw
$template.Replace('__HELPERS__', $helpers).Replace('__DRAW__', $draw) | Set-Content -LiteralPath '.\render-card.cpp' -Encoding utf8
& cl.exe /nologo /std:c++17 /EHsc /MT /O2 /W4 /WX /DNDEBUG /DNOMINMAX /DUNICODE /D_UNICODE /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 /DWIN32_LEAN_AND_MEAN /I $native render-card.cpp $library /link d2d1.lib dwrite.lib ole32.lib windowscodecs.lib gdi32.lib user32.lib gdiplus.lib
if ($LASTEXITCODE) { throw "MSVC failed $LASTEXITCODE" }
& .\render-card.exe
if ($LASTEXITCODE) { throw "Offscreen check failed $LASTEXITCODE" }
