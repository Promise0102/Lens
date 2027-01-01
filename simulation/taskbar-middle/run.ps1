$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$test=Join-Path $PSScriptRoot ('build-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $test | Out-Null
Push-Location -LiteralPath $test
try {
    & cl.exe /nologo /W4 /WX /EHsc /utf-8 /std:c++17 /MT /O2 /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\fixture.cpp" /Fe:fixture.exe /link ole32.lib oleaut32.lib dwmapi.lib user32.lib shell32.lib uuid.lib @rust
    if($LASTEXITCODE){throw 'Simulation failed to compile.'}
    & .\fixture.exe
    if($LASTEXITCODE){throw 'Simulation failed.'}
    & cl.exe /nologo /W4 /WX /EHsc /utf-8 /std:c++17 /MT /O2 /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\backing.cpp" /Fe:backing.exe /link user32.lib gdi32.lib @rust
    if($LASTEXITCODE){throw 'Backing fixture compile failed'}
    & .\backing.exe
    if($LASTEXITCODE){throw 'Backing fixture failed'}
} finally {
    Pop-Location
    foreach($name in 'fixture.obj','fixture.exe','backing.obj','backing.exe'){
        $item=Join-Path $test $name
        if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item}
    }
    [IO.Directory]::Delete($test,$false)
}
