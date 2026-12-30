# This test builds a memory-only mock. Never loads icons from an installed app.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Icon-Fixture-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
$source=[IO.File]::ReadAllText("$native\platform\windows\dynamic_island\island_window.cpp")
$start=$source.IndexOf('    void PlayerBadge(', [StringComparison]::Ordinal)
$end=$source.IndexOf('    void Compact(float w, float h, float alpha)',[StringComparison]::Ordinal)
if($start -lt 0 -or $end -le $start){throw 'Missing production compact rendering methods'}
[IO.File]::WriteAllText("$tmp\draw.inl",$source.Substring($start,$end-$start),[Text.UTF8Encoding]::new($false))
Push-Location -LiteralPath $tmp
try{
    & cl.exe /nologo /W4 /WX /O2 /MT /EHsc /utf-8 /std:c++17 /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 "/I$native" "/I$tmp" "$PSScriptRoot\fixture.cpp" /Fe:fixture.exe /link /OPT:REF "$lib\lume-widget-ui.lib" d2d1.lib dwrite.lib ole32.lib windowscodecs.lib gdi32.lib user32.lib gdiplus.lib
    if($LASTEXITCODE){throw 'Player icon fixture compile failed'}
    & .\fixture.exe $PSScriptRoot
    if($LASTEXITCODE){throw 'Player icon fixture failed'}
}finally{Pop-Location}
