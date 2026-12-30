$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$build=Join-Path $PSScriptRoot ('playback-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build |Out-Null
Push-Location -LiteralPath $build
try{
    & cl.exe /nologo /W4 /WX /utf-8 /O2 /EHsc /std:c++17 /MT /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\playback.cpp" /Fe:playback.exe /link ole32.lib oleaut32.lib user32.lib
    if($LASTEXITCODE){throw 'Playback simulation build failed'}
    & .\playback.exe
    if($LASTEXITCODE){throw 'Playback simulation failed'}
}finally{
    Pop-Location
    foreach($leaf in 'playback.obj','playback.exe'){
        $item=Join-Path $build $leaf
        if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item}
    }
    [IO.Directory]::Delete($build,$false)
}
