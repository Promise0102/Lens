param([string]$Package,[string]$Setup,[string]$PreviousPackage,[string]$PreviousRustPackage)
$ErrorActionPreference='Stop'
$repo=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $repo 'rust\Cargo.toml'
$testBase=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$unique='Lens-SelfTest-'+[guid]::NewGuid().ToString('N')
$sandbox=Join-Path $testBase $unique
$fixture=Join-Path $sandbox 'payload'
$root=Join-Path $fixture 'Lens'
$previous=$env:LENS_SETUP_FIXTURES
$priorZip=$env:LENS_CHECK_RELEASE_ZIP
$priorExe=$env:LENS_CHECK_RELEASE_EXE
if([bool]$Package -xor [bool]$Setup){throw 'Supply both -Package and -Setup.'}
if($Package){
    $zipInput=(Resolve-Path -LiteralPath $Package).Path
    $setupInput=(Resolve-Path -LiteralPath $Setup).Path
}

if($PreviousPackage){
    if(!$Package){throw 'Supply the current installer and ZIP for an upgrade test.'}
    $oldArchive=(Resolve-Path -LiteralPath $PreviousPackage).Path
    if((Get-FileHash -LiteralPath $oldArchive).Hash -ine '70725883c1e0f688c03e0df5f4233b0efc85112603694f9b750a5a9141067fb0'){
        throw 'Expected the unmodified public 1.1.7.24 Windows ZIP.'
    }
}
if($PreviousRustPackage -and !$Package){throw 'Supply the current installer and ZIP for a Rust upgrade test.'}

function New-LauncherFixture([string]$File,[string]$Title,[string]$Company,[string]$Version) {
    $name=[IO.Path]::GetFileName($File)
    $parts=$Version.Replace('.',',')
    $record=@"
#pragma code_page(65001)
1 VERSIONINFO
 FILEVERSION $parts
 PRODUCTVERSION $parts
 FILEOS 0x40004L
 FILETYPE 0x1L
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "CompanyName", "$Company"
   VALUE "FileDescription", "$Title"
   VALUE "FileVersion", "$Version"
   VALUE "ProductName", "$Title"
   VALUE "ProductVersion", "$Version"
   VALUE "OriginalFilename", "$name"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"@
    [IO.File]::WriteAllText("$sandbox\fixture.rc",$record,[Text.UTF8Encoding]::new($false))
    & rc.exe /nologo /c65001 /fo "$sandbox\fixture.res" "$sandbox\fixture.rc"
    if ($LASTEXITCODE -ne 0) {throw 'Fixture resources failed.'}
    # Inert PE version resources only, with no code or entry point.
    & link.exe /nologo /machine:x64 /dll /noentry "/out:$File" "$sandbox\fixture.res"
    if ($LASTEXITCODE -ne 0) {throw 'Fixture link failed.'}
}

New-Item -ItemType Directory -Path $sandbox -ErrorAction Stop | Out-Null
try {
    if($PreviousRustPackage){
        # Verify and extract the same private copy, never a live installation.
        $rustArchive=Join-Path $sandbox 'prior-rust.zip'
        [IO.File]::Copy((Resolve-Path -LiteralPath $PreviousRustPackage).Path,$rustArchive,$false)
        if((Get-FileHash -LiteralPath $rustArchive -Algorithm SHA256).Hash -ine '941173820db1aafc634cb4701c696898451c44b728d8b3df3f65389bcd3ed5e7'){
            throw 'Expected the unmodified public 1.1.7.25 Windows ZIP.'
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($rustArchive,(Join-Path $sandbox 'prior-rust'))
    }
    New-Item -ItemType Directory -Path "$root\ui","$root\Data","$sandbox\newer" -Force | Out-Null
    $icon=Join-Path $repo 'Lumedesktop-1.1.7\native-rebuild\packaging\Lume-Prism.ico'
    Copy-Item -LiteralPath $icon -Destination "$root\Lens.ico"
    [IO.File]::WriteAllText("$sandbox\test-run.marker",'isolated')
    [IO.File]::WriteAllText((Join-Path $root ('ui\'+[char]0x56fe+[char]0x6807+'.txt')),'package')
    [IO.File]::WriteAllText("$root\Data\mine.txt",'do not unpack')
    $oldTitle=([string][char]0x68f1)+[char]0x5149+[char]0x684c+[char]0x9762
    New-LauncherFixture "$root\Lens.exe" 'Lens' 'Lens' '1.1.7.26'
    New-LauncherFixture "$sandbox\LumaDesk.exe" $oldTitle 'LumaDesk' '1.1.7.13'
    New-LauncherFixture "$sandbox\newer\Lens.exe" 'Lens' 'Lens' '1.1.7.27'
    foreach ($rel in 'AppData\Engine\settings.ini','AppData\Engine\Mods\local@zen-startmenu-acrylic.ini',
        'AppData\Engine\Mods\local@zen-notificationcenter-acrylic.ini','AppData\Engine\Mods\local@windows-11-settings-styler-fork.ini',
        'AppData\Engine\Mods\64\local@zen-explorer-styler_1.dll','AppData\Engine\Mods\64\local@zen-startmenu-acrylic_2.dll',
        'AppData\Engine\Mods\64\local@zen-notificationcenter-acrylic_3.dll','AppData\Engine\Mods\64\local@windows-11-settings-styler-fork_4.dll',
        'AppData\settings.ini','AppData\Engine\Mods\local@zen-explorer-styler.ini','AppData\Engine\Mods\64\other-runtime.dll','windhawk.ini') {
        $name=Join-Path "$root\Glass\Windhawk" $rel
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($name)) | Out-Null
        [IO.File]::WriteAllText($name,'fixture')
    }
    foreach ($format in 'tar','utf8') {
        $sample=Join-Path $sandbox "$format.zip"
        if ($format -eq 'tar') {
            & tar.exe -a -cf $sample -C $fixture Lens
            if ($LASTEXITCODE -ne 0) {throw 'Test archive creation failed.'}
        } else {
            Add-Type -AssemblyName System.IO.Compression.FileSystem
            [IO.Compression.ZipFile]::CreateFromDirectory($root,$sample,[IO.Compression.CompressionLevel]::Optimal,$true,[Text.Encoding]::UTF8)
        }
        & "$PSScriptRoot\build.ps1" -Package $sample -Output "$sandbox\$format.exe"
    }
    if($PreviousPackage){
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($oldArchive,(Join-Path $sandbox 'prior-release'))
    }
    $env:LENS_SETUP_FIXTURES=$sandbox
    $env:LENS_CHECK_RELEASE_ZIP=$zipInput
    $env:LENS_CHECK_RELEASE_EXE=$setupInput
    & cargo.exe test --manifest-path $manifest --locked -p lens-installer --target x86_64-pc-windows-msvc -- --include-ignored --test-threads=1
    if ($LASTEXITCODE -ne 0) {throw 'Installer checks failed.'}
} finally {
    $env:LENS_SETUP_FIXTURES=$previous
    $env:LENS_CHECK_RELEASE_ZIP=$priorZip
    $env:LENS_CHECK_RELEASE_EXE=$priorExe
    if (Test-Path -LiteralPath $sandbox) {
        $resolved=(Resolve-Path -LiteralPath $sandbox).Path
        if ([IO.Path]::GetDirectoryName($resolved) -eq $testBase -and
            [IO.Path]::GetFileName($resolved) -eq $unique -and
            $resolved -eq $sandbox -and
            !((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
