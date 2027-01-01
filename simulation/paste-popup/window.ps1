param([string]$BuildDir)
# Compile and present the synthetic text picker only on a disposable desktop.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
foreach($file in @("$root\toolchain\env.ps1","$root\..\Lume-MiFi\toolchain\env.ps1")){
    if(Test-Path -LiteralPath $file){. $file;break}
}
if(!$BuildDir){$BuildDir="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"}
$lib=(Resolve-Path -LiteralPath $BuildDir).Path
$refs=& "$PSScriptRoot\..\host-libs.ps1" -BuildDir $lib
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$work=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Paste-Window-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $work)
$options=@('/nologo','/W4','/WX','/permissive-','/EHsc','/utf-8','/DWIN32','/D_WINDOWS','/DUNICODE',
  '/D_UNICODE','/DWIN32_LEAN_AND_MEAN','/DNOMINMAX','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00',
  '/std:c++17','/O1','/MT',"/I$native")
Push-Location -LiteralPath $work
try {
    # The private-desktop fixture supplies its own rejecting material stubs.
    $refs=$refs|Where-Object {$_ -notin 'lume-widget-material.lib','lume-wallpaper-static-image.lib'}
    Push-Location -LiteralPath $lib
    try {
        & cl.exe @options "/Fo:$work\window.obj" "/Fe:$work\window.exe" "$PSScriptRoot\window.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
    } finally {Pop-Location}
    if($LASTEXITCODE){throw 'Unable to build the isolated popup test.'}
    & "$work\window.exe"
    if($LASTEXITCODE){throw "Private desktop popup test failed ($LASTEXITCODE)."}
} finally {
    Pop-Location
    if((Resolve-Path -LiteralPath $work).Path -ceq $work -and
       [IO.Path]::GetFileName($work) -match '^Lens-Paste-Window-[0-9a-f]{32}$' -and
       !((Get-Item -LiteralPath $work).Attributes -band [IO.FileAttributes]::ReparsePoint)){
        foreach($name in 'window.exe','window.obj'){
            $path=Join-Path $work $name
            if(Test-Path -LiteralPath $path -PathType Leaf){Remove-Item -LiteralPath $path}
        }
        [IO.Directory]::Delete($work,$false)
    }
}
