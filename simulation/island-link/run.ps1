$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$window=[IO.File]::ReadAllText("$native\platform\windows\dynamic_island\island_window.cpp")
$helpers=[IO.File]::ReadAllText("$root\simulation\render-card.in")
function Read-IslandSection([string]$Text,[string]$Start,[string]$End){
    $left=$Text.IndexOf($Start,[StringComparison]::Ordinal)
    $right=$Text.IndexOf($End,$left,[StringComparison]::Ordinal)
    if($left -lt 0 -or $right -le $left){throw "Missing test anchor $Start"}
    $Text.Substring($left,$right-$left)
}
$build=Join-Path $PSScriptRoot ('mock-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build |Out-Null
try{
    $code=(Read-IslandSection $window '    void ResetLink()' '    void OpenLink(')+(Read-IslandSection $window '    island_link::Sheet::Zone LinkZone(' '    void SyncFileIcons(')
    $wic=Read-IslandSection $helpers 'void Check(' 'struct Sample {'
    [IO.File]::WriteAllText("$build\actions.inl",$code,[Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllText("$build\wic.inl",$wic,[Text.UTF8Encoding]::new($false))
    $refs=& "$PSScriptRoot\..\host-libs.ps1" -BuildDir $lib
    Push-Location $lib
    try{
    & cl.exe /nologo /std:c++17 /W4 /WX /utf-8 /EHsc /MT /O2 /DUNICODE /D_UNICODE /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 /DWIN32_LEAN_AND_MEAN "/I$native" "/I$build" "/Fo:$build\fixture.obj" "/Fe:$build\fixture.exe" "$PSScriptRoot\fixture.cpp" /link /OPT:REF @refs
    }finally{Pop-Location}
    if($LASTEXITCODE){throw 'MSVC compilation failed'}
    Push-Location $PSScriptRoot
    try{& "$build\fixture.exe";if($LASTEXITCODE){throw 'Offline test failed'}}finally{Pop-Location}
}finally{
    foreach($name in 'actions.inl','wic.inl','fixture.obj','fixture.exe'){
        $path=Join-Path $build $name
        if(Test-Path -LiteralPath $path){Remove-Item -LiteralPath $path}
    }
    [IO.Directory]::Delete($build,$false)
}
