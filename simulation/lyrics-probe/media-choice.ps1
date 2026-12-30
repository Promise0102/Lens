# No real media sessions or media controls. Compile and run a pure policy fixture.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('LensMediaPolicy-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
try{
    & cl.exe /nologo /W4 /WX /EHsc /O1 /std:c++17 /MT /utf-8 /DNOMINMAX "/I$native" "/Fo:$tmp\choices.obj" "/Fe:$tmp\choices.exe" "$PSScriptRoot\media-choice.cpp"
    if($LASTEXITCODE){throw 'Policy compile failed'}
    & "$tmp\choices.exe"
    if($LASTEXITCODE){throw 'Policy test failed'}
}finally{
    foreach($leaf in 'choices.obj','choices.exe'){
        $p=Join-Path $tmp $leaf
        if(Test-Path -LiteralPath $p -PathType Leaf){Remove-Item -LiteralPath $p}
    }
    [IO.Directory]::Delete($tmp,$false)
}
