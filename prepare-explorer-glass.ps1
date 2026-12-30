# Build-time packaging only. This script never starts Windhawk or Explorer.
[CmdletBinding()]
param(
    [string]$SourceRoot=(Join-Path $PSScriptRoot 'upstream-review\windhawk-2.0.0-beta.1'),
    [switch]$VerifyOnly
)
$ErrorActionPreference='Stop'
$bundle=Join-Path $PSScriptRoot 'third-party\ExplorerGlass'
$runtime=Join-Path $bundle 'Windhawk'
$header=Join-Path $PSScriptRoot 'Lumedesktop-1.1.7\native-rebuild\apps\shell\explorer_glass_files.h'
$source=if($VerifyOnly){$runtime}else{Join-Path $SourceRoot 'zen-portable'}
$modId='local@zen-explorer-styler'
$modConfig="AppData\Engine\Mods\$modId.ini"
$modSource="AppData\ModsSource\$modId.wh.cpp"
$appTargets='explorer.exe|SystemSettings.exe|StartMenuExperienceHost.exe|SearchHost.exe|SearchApp.exe|ShellExperienceHost.exe|ShellHost.exe'
$shellMods=@(
  @{name='zen-startmenu-acrylic'; bit=1; ver='4.1.13'; targets='StartMenuExperienceHost.exe|SearchHost.exe|SearchApp.exe'; custom='SimplyTransparent'},
  @{name='zen-notificationcenter-acrylic'; bit=4; ver='4.2.4'; targets='ShellExperienceHost.exe|ShellHost.exe'; custom='TranslucentShell'},
  @{name='windows-11-settings-styler-fork'; bit=8; ver='4.2.7'; targets='SystemSettings.exe'; custom='TranslucentSettings'}
)
$utf8=[Text.UTF8Encoding]::new($false)

function Get-PlainPackageFile([string]$base,[string]$relative){
    $item=Get-Item -LiteralPath $base -Force
    if(!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Invalid base: $base"}
    foreach($component in $relative.Split('\')){
        if(!$component -or $component -in '.','..' -or $component.Contains(':')){throw "Unsafe component: $relative"}
        $item=Get-Item -LiteralPath (Join-Path $item.FullName $component) -Force
        if($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw "Unexpected file redirection: $relative"}
    }
    if($item.PSIsContainer){throw "File expected: $relative"}
    return $item.FullName
}
function Assert-IniValues([string]$rel,[string[]]$expected) {
    $lines=[IO.File]::ReadAllLines((Get-PlainPackageFile $source $rel))
    foreach($setting in $expected){
        $key=$setting.Split('=')[0]+'='
        $got=@($lines | Where-Object {$_.TrimStart().StartsWith($key,[StringComparison]::OrdinalIgnoreCase)})
        if($got.Count -ne 1 -or $got[0] -cne $setting){throw "Unexpected setting in $rel for $key"}
    }
}
function Assert-NoExtras([string]$path,[string[]]$allowed) {
    if(!(Test-Path -LiteralPath $path)){return}
    $root=Get-Item -LiteralPath $path -Force
    if(!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Invalid runtime folder'}
    $stack=[Collections.Generic.Stack[string]]::new()
    $stack.Push($root.FullName)
    while($stack.Count){
        foreach($f in Get-ChildItem -LiteralPath $stack.Pop() -Force){
            if($f.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected destination link'}
            $name=$f.FullName.Substring($root.FullName.Length+1)
            if($f.PSIsContainer){
                if(!($allowed | Where-Object {$_.StartsWith($name+'\',[StringComparison]::OrdinalIgnoreCase)})){throw "Unexpected runtime directory: $name"}
                $stack.Push($f.FullName)
            }elseif($name -notin $allowed){throw "Unexpected runtime file: $name"}
        }
    }
}

$incoming=if($VerifyOnly){$bundle}else{$SourceRoot}
$sources=@{
    'Zen-LICENSE.txt'='3972DC9744F6499F0F9B2DBF76696F2AE7AD8AF9B23DDE66D6AF86C9DFB36986'
    'Windhawk-LICENSE.txt'='CA24EBC0D4FA9C155C6F9459DD1DB7D762C09C0200B3793D00B5D09E60ABF431'
    'zen-explorer.wh.cpp'='633677CD49EF4B0DBE869943BDB28C542DF004F74E1F731B7CADE2CEC243999D'
    'zen-startmenu-acrylic.wh.cpp'='f8fd93344a4585a9a4fdc242bb86d0c0e3f4bdeea65baf2a298cab5020818ea5'
    'zen-notificationcenter-acrylic.wh.cpp'='1920540f15bdd076e42517805499bf134c54a88fc1109d4a0c40c8cadabcc79b'
    'windows-11-settings-styler-fork.wh.cpp'='13c7751dcabbde1cbb4623ef7a823b0933a8b6823021d33e4b1b542ce081c2af'
}
foreach($leaf in $sources.Keys){
    $file=Get-PlainPackageFile $incoming $leaf
    if((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $sources[$leaf]){throw "Source mismatch: $leaf"}
}
$raw=[IO.File]::ReadAllText((Get-PlainPackageFile $incoming 'zen-explorer.wh.cpp'))
$local=[IO.File]::ReadAllText((Get-PlainPackageFile $source $modSource))
if($raw.Replace([string][char]13,'') -cne $local.Replace([string][char]13,'')){throw 'Installed module source differs from the upstream source.'}
$ini=[IO.File]::ReadAllText((Get-PlainPackageFile $source $modConfig))
$match=[regex]::Match($ini,'(?m)^LibraryFileName=(local@zen-explorer-styler_1\.7\.21_[0-9]+\.dll)\r?$')
if(!$match.Success){throw 'Missing the 1.7.21 amd64 module filename.'}
$module=$match.Groups[1].Value
Assert-IniValues $modConfig @("LibraryFileName=$module",'Disabled=0','Include=explorer.exe','Exclude=','Architecture=x86-64','Version=1.7.21','theme=ZenTranslucent','contextMenuEnable=0','backgroundTranslucentEffect=','backgroundTranslucentEffectRegion=','tintPreset=followSystem','tintOpacity=23','fieldOpacity=0','textColorMode=system')
Assert-IniValues 'AppData\settings.ini' @('DisableUpdateCheck=1','LoggingVerbosity=0')
Assert-IniValues 'AppData\Engine\settings.ini' @("Include=$appTargets",'Exclude=*','InjectIntoCriticalProcesses=0','InjectIntoIncompatiblePrograms=0','InjectIntoGames=0')
Assert-IniValues 'windhawk.ini' @('Portable=1','EnginePath=Engine\2.0.0','AppDataPath=AppData')
Assert-IniValues 'Engine\2.0.0\engine.ini' @('Portable=1','AppDataPath=..\..\AppData\Engine')
# Only the official portable background process and its config CLI are used.
# No standalone tool mods, desktop UI or runtime seed copies are distributed.
$files=@('command-line.txt','windhawk-cli.exe','windhawk-core.dll',
    'windhawk.exe','windhawk.ini','Engine\2.0.0\engine.ini',
    'AppData\settings.ini','AppData\Engine\settings.ini',$modConfig,$modSource,"AppData\Engine\Mods\64\$module")
foreach($entry in $shellMods){
    $id='local@'+$entry.name
    $relIni="AppData\Engine\Mods\$id.ini"
    $relSource="AppData\ModsSource\$id.wh.cpp"
    $upstream=[IO.File]::ReadAllText((Get-PlainPackageFile $incoming ($entry.name+'.wh.cpp')))
    $installed=[IO.File]::ReadAllText((Get-PlainPackageFile $source $relSource))
    if($upstream.Replace([string][char]13,'') -cne $installed.Replace([string][char]13,'')){throw "Source differs from upstream for $id"}
    $cfg=[IO.File]::ReadAllText((Get-PlainPackageFile $source $relIni))
    $dll=[regex]::Match($cfg,'(?m)^LibraryFileName=('+[regex]::Escape($id+'_'+$entry.ver+'_')+'[0-9]+\.dll)\r?$')
    if(!$dll.Success){throw "Unexpected module filename $id"}
    $entry.dll=$dll.Groups[1].Value
    $blur=@{1=5;4=3;8=0}[$entry.bit]
    $lum=if($entry.bit -eq 8){10}else{20}
    Assert-IniValues $relIni @("LibraryFileName=$($entry.dll)",'Disabled=0',"Include=$($entry.targets)",'Exclude=','Architecture=x86-64',"Version=$($entry.ver)","theme=$($entry.custom)","blurPreset=$blur",'opacityPreset=0',"luminosityPreset=$lum",'bgColorMode=Default','textColorMode=default')
    $files+=@($relIni,$relSource,"AppData\Engine\Mods\64\$($entry.dll)")
}
foreach($arch in '32','64'){
    foreach($file in 'msdia140_windhawk.dll','symsrv_windhawk.dll','symsrv.yes','windhawk.dll'){
        $files+="Engine\2.0.0\$arch\$file"
    }
}
foreach($file in 'libc++.whl','libunwind.whl','windhawk-mod-shim.dll'){
    $files+="AppData\Engine\Mods\64\$file"
    if(!$VerifyOnly) {
        $a=Get-PlainPackageFile $source "ModsRuntime\64\$file"
        $b=Get-PlainPackageFile $source "AppData\Engine\Mods\64\$file"
        if((Get-FileHash -LiteralPath $a).Hash -ne (Get-FileHash -LiteralPath $b).Hash){throw "Runtime mismatch for $file"}
    }
}
if($files.Count -ne 31){throw 'Unexpected compact runtime file count.'}
Assert-NoExtras $runtime $files
if(!$VerifyOnly){
    [void][IO.Directory]::CreateDirectory($runtime)
    foreach($leaf in $sources.Keys){Copy-Item -LiteralPath (Get-PlainPackageFile $incoming $leaf) -Destination $bundle -Force}
    foreach($rel in $files){
        $src=Get-PlainPackageFile $source $rel
        $dest=Join-Path $runtime $rel
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
        if($rel -ceq 'windhawk.ini'){
            $settings=[regex]::Replace([IO.File]::ReadAllText($src),'(?m)^CompilerPath=[^\r\n]*','CompilerPath=')
            [IO.File]::WriteAllText($dest,$settings,[Text.Encoding]::Unicode)
        }elseif($rel -ceq 'AppData\settings.ini'){
            $settings=[regex]::Replace([IO.File]::ReadAllText($src),'(?m)^HideTrayIcon=[01](?=\r?$)','HideTrayIcon=1')
            [IO.File]::WriteAllText($dest,$settings,[Text.Encoding]::Unicode)
        }else{
            Copy-Item -LiteralPath $src -Destination $dest -Force
            if((Get-FileHash -LiteralPath $src).Hash -ne (Get-FileHash -LiteralPath $dest).Hash){throw "Copy failed: $rel"}
        }
    }
}
Assert-NoExtras $runtime $files
$source=$runtime
Assert-IniValues 'windhawk.ini' @('CompilerPath=','UIPath=','Portable=1','EnginePath=Engine\2.0.0','AppDataPath=AppData')
Assert-IniValues 'AppData\settings.ini' @('HideTrayIcon=1','DisableUpdateCheck=1','DontAutoShowToolkit=1','DisableToolkitHotkey=1')
$lines=@('#pragma once','','// Generated by prepare-explorer-glass.ps1. Paths are relative to Windhawk.',
    'namespace lume::shell::explorer_files {','struct File { const wchar_t* path; const char* sha; };','inline constexpr File files[] = {')
$count=0
foreach($rel in ($files|Sort-Object)){
    $path=Get-PlainPackageFile $runtime $rel
    if([IO.Path]::GetExtension($rel) -notin '.exe','.dll','.whl' -and $rel -notin 'windhawk.ini','Engine\2.0.0\engine.ini'){continue}
    $hash=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    $lines+=('    {L"'+$rel.Replace('\','\\')+'", "'+$hash+'"},')
    $count++
}
$lines+=@('};',('inline constexpr wchar_t targets[] = L"'+$appTargets+'";'),
    'struct Style { unsigned mask; const wchar_t *id, *library, *targets, *custom; };',
    'inline constexpr Style modules[] = {',
    ('    {2, L"'+$modId+'", L"'+$module+'", L"explorer.exe", L"ZenTranslucent"},'))
foreach($entry in $shellMods){
    $lines+=('    {'+$entry.bit+', L"local@'+$entry.name+'", L"'+$entry.dll+'", L"'+$entry.targets+'", L"'+$entry.custom+'"},')
}
$lines+=@('};','} // namespace lume::shell::explorer_files','')
$body=$lines -join [char]10
if($VerifyOnly){
    if([IO.File]::ReadAllText($header).Replace([string][char]13,'') -cne $body){throw 'Runtime does not match the compiled file manifest.'}
}elseif(!(Test-Path -LiteralPath $header) -or [IO.File]::ReadAllText($header) -cne $body){
    [IO.File]::WriteAllText($header,$body,$utf8)
}
Write-Output ("ExplorerGlass: {0} runtime files, {1} pinned, 4 shell styles" -f $files.Count,$count)
