$ErrorActionPreference='Stop'
$compiler=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$testBase=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$unique='LumaDesk-SelfTest-'+[guid]::NewGuid().ToString('N')
$sandbox=Join-Path $testBase $unique
$fixture=Join-Path $sandbox 'payload'
$oldTitle=([string][char]0x68f1)+[char]0x5149+[char]0x684c+[char]0x9762
$title='Lens'
$root=Join-Path $fixture $title
$sample=Join-Path $sandbox 'sample.zip'
$hostFile=Join-Path $sandbox 'selfcheck.exe'
$common=@('/nologo','/platform:x64','/codepage:65001','/r:System.Core.dll','/r:System.IO.Compression.dll',"/out:$hostFile","/main:LumaSetup.SelfTest",'/r:System.Drawing.dll','/r:System.Windows.Forms.dll','/r:Microsoft.CSharp.dll',"$PSScriptRoot\Files.cs","$PSScriptRoot\Setup.cs","$PSScriptRoot\SelfTest.cs")
if(Test-Path -LiteralPath $sandbox){throw 'Test folder already exists.'}
try {
    New-Item -ItemType Directory -Path "$root\ui","$root\Data" -Force | Out-Null
    $icon=Join-Path $PSScriptRoot '..\Lumedesktop-1.1.7\native-rebuild\packaging\Lume-Prism.ico'
    if(Test-Path -LiteralPath $icon) {Copy-Item -LiteralPath $icon -Destination "$root\Lens.ico"}
    [IO.File]::WriteAllText((Join-Path $sandbox 'test-run.marker'),'isolated')
    [IO.File]::WriteAllText((Join-Path $root ('ui\'+[char]0x56fe+[char]0x6807+'.txt')),'package')
    [IO.File]::WriteAllText((Join-Path $root 'Data\mine.txt'),'do not unpack')
    $fake='using System.Reflection;[assembly: AssemblyTitle("'+$title+'")][assembly: AssemblyProduct("'+$title+'")][assembly: AssemblyCompany("Lens")][assembly: AssemblyFileVersion("1.1.7.20")] public class NoEntryPoint {}'
    [IO.File]::WriteAllText((Join-Path $sandbox 'mock.cs'),$fake)
    & $compiler /nologo /platform:x64 /codepage:65001 /target:library "/out:$root\Lens.exe" "$sandbox\mock.cs"
    if ($LASTEXITCODE -ne 0) {throw 'Unable to create inert version-resource fixture.'}
    $legacy='using System.Reflection;[assembly: AssemblyTitle("'+$oldTitle+'")][assembly: AssemblyProduct("'+$oldTitle+'")][assembly: AssemblyCompany("LumaDesk")][assembly: AssemblyFileVersion("1.1.7.13")] public class OldNoEntryPoint {}'
    [IO.File]::WriteAllText((Join-Path $sandbox 'mock-old.cs'),$legacy)
    & $compiler /nologo /platform:x64 /codepage:65001 /target:library "/out:$sandbox\LumaDesk.exe" "$sandbox\mock-old.cs"
    if ($LASTEXITCODE -ne 0) {throw 'Unable to create previous launcher fixture.'}
    & $compiler @common
    if ($LASTEXITCODE -ne 0) {throw 'Test compilation failed.'}
    & $hostFile $sandbox prepare
    if ($LASTEXITCODE -ne 0) {throw 'Fixture creation failed.'}
    foreach($format in 'tar','utf8') {
        $sample=Join-Path $sandbox "$format.zip"
        if($format -eq 'tar') {
            & tar.exe -a -cf $sample -C $fixture $title
            if ($LASTEXITCODE -ne 0) {throw 'Test archive creation failed.'}
        } else {
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            [IO.Compression.ZipFile]::CreateFromDirectory($root,$sample,[IO.Compression.CompressionLevel]::Optimal,$true,[Text.Encoding]::UTF8)
        }
        & "$PSScriptRoot\build.ps1" -Package $sample -Output (Join-Path $sandbox "test-setup-$format.exe")
        # The test runner uses isolated shortcut paths and never starts a setup form.
        & $compiler @common "/resource:$sample,Desktop.zip"
        if ($LASTEXITCODE -ne 0) {throw 'Test runner compilation failed.'}
        $mock=Join-Path $sandbox "LumaDesk-SelfTest-$format"
        New-Item -ItemType Directory -Path $mock | Out-Null
        [IO.File]::WriteAllText((Join-Path $mock 'test-run.marker'),'isolated')
        Copy-Item -LiteralPath "$sandbox\LumaDesk.exe" -Destination "$mock\LumaDesk.exe"
        & $hostFile $mock
        if ($LASTEXITCODE -ne 0) {throw 'Installer checks failed.'}
    }
} finally {
    if(Test-Path -LiteralPath $sandbox) {
        $resolved=(Resolve-Path -LiteralPath $sandbox).Path
        if([IO.Path]::GetDirectoryName($resolved) -eq $testBase -and
            [IO.Path]::GetFileName($resolved) -eq $unique -and
            $resolved -eq $sandbox -and
            !((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
