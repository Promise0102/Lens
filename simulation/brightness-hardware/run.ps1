$ErrorActionPreference='Stop'
$work=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"}
$native=(Resolve-Path "$work\Lumedesktop-1.1.7\native-rebuild").Path
$build=Join-Path $PSScriptRoot ("mock-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build | Out-Null
Push-Location $build
try {
    & cl.exe /nologo /utf-8 /std:c++17 /MT /W4 /WX /O2 /EHsc /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\fixture.cpp" /Fe:fixture.exe
    if($LASTEXITCODE){throw 'Cannot compile mock display test.'}
    & .\fixture.exe
    if($LASTEXITCODE){throw 'Display routing test failed.'}
}finally{
    Pop-Location
    foreach($name in 'fixture.exe','fixture.obj'){
        $file=Join-Path $build $name
        if(Test-Path -LiteralPath $file){Remove-Item -LiteralPath $file}
    }
    [IO.Directory]::Delete($build,$false)
}
